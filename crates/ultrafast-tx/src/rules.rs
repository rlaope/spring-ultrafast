//! Rollback rules: Spring's `RollbackRuleAttribute`, `NoRollbackRuleAttribute`,
//! `RuleBasedTransactionAttribute` and `TransactionAttributeEditor`.
//!
//! Java decides by exception *class hierarchy*. Rust errors have no superclasses, so an error
//! is described by a [`Thrown`] value: a list of levels, level 0 being the thrown type and
//! each following level its "superclass". For a Rust error the levels are the error itself
//! followed by its `source()` chain; for the ported Spring tests (and anyone who wants an
//! explicit hierarchy) [`ExceptionClass`] models a Java class chain.
//!
//! Default rule (no rule matches): Spring rolls back on unchecked exceptions only. Rust has
//! no checked exceptions, so every Rust `Err` counts as unchecked and rolls back (this is
//! Spring 6.2's `rollbackOn = ALL_EXCEPTIONS` mode); a Java-modelled class is unchecked when
//! its chain contains `java.lang.RuntimeException` or `java.lang.Error`. A panic always
//! rolls back.

use std::any::TypeId;
use std::borrow::Cow;
use std::error::Error as StdError;
use std::fmt;
use std::sync::Arc;

use crate::definition::{PREFIX_TIMEOUT, READ_ONLY_MARKER, TransactionDefinition};
use crate::error::TransactionError;

/// Spring: `RuleBasedTransactionAttribute.PREFIX_ROLLBACK_RULE`.
pub const PREFIX_ROLLBACK_RULE: &str = "-";
/// Spring: `RuleBasedTransactionAttribute.PREFIX_COMMIT_RULE`.
pub const PREFIX_COMMIT_RULE: &str = "+";

/// A Java-style exception class: a name and a superclass. Spring: `Class<? extends Throwable>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionClass {
    /// Fully qualified name, e.g. `java.io.IOException`.
    pub name: Cow<'static, str>,
    /// The superclass, `None` for `java.lang.Throwable` (or for a non-throwable root).
    pub parent: Option<Arc<ExceptionClass>>,
}

impl ExceptionClass {
    /// A class with the given superclass.
    pub fn new(name: impl Into<Cow<'static, str>>, parent: Option<&ExceptionClass>) -> Self {
        ExceptionClass {
            name: name.into(),
            parent: parent.map(|p| Arc::new(p.clone())),
        }
    }

    /// `java.lang.Throwable`.
    pub fn throwable() -> Self {
        Self::new("java.lang.Throwable", None)
    }

    /// `java.lang.Exception`.
    pub fn exception() -> Self {
        Self::new("java.lang.Exception", Some(&Self::throwable()))
    }

    /// `java.lang.RuntimeException`.
    pub fn runtime_exception() -> Self {
        Self::new("java.lang.RuntimeException", Some(&Self::exception()))
    }

    /// `java.lang.Error`.
    pub fn error() -> Self {
        Self::new("java.lang.Error", Some(&Self::throwable()))
    }

    /// A subclass of `self`.
    pub fn subclass(&self, name: impl Into<Cow<'static, str>>) -> Self {
        Self::new(name, Some(self))
    }

    /// This class and its superclasses, most specific first.
    pub fn chain(&self) -> Vec<&ExceptionClass> {
        let mut out = vec![self];
        let mut cur = self;
        while let Some(p) = &cur.parent {
            out.push(p);
            cur = p;
        }
        out
    }

    /// Whether the chain reaches `java.lang.Throwable`.
    pub fn is_throwable(&self) -> bool {
        self.chain().iter().any(|c| c.name == "java.lang.Throwable")
    }

    /// Spring's default rollback condition: `RuntimeException` or `Error`.
    pub fn is_unchecked(&self) -> bool {
        self.chain()
            .iter()
            .any(|c| c.name == "java.lang.RuntimeException" || c.name == "java.lang.Error")
    }
}

/// One level of a thrown error's hierarchy.
pub struct Level<'a> {
    /// Type or class name.
    pub name: Cow<'a, str>,
    /// Rust type id, when the level's static type is known.
    pub type_id: Option<TypeId>,
    /// The error value at this level, when it is a `std::error::Error`.
    pub error: Option<&'a (dyn StdError + 'static)>,
}

/// A thrown error as seen by rollback rules. Spring: the `Throwable` passed to `rollbackOn`.
pub struct Thrown<'a> {
    /// Level 0 = thrown type, then its "superclasses".
    pub levels: Vec<Level<'a>>,
    /// Whether the default rule rolls back.
    pub unchecked: bool,
}

impl<'a> Thrown<'a> {
    /// A Java-modelled exception of class `c`.
    pub fn of_class(c: &'a ExceptionClass) -> Self {
        Thrown {
            levels: c
                .chain()
                .into_iter()
                .map(|c| Level {
                    name: Cow::Borrowed(&*c.name),
                    type_id: None,
                    error: None,
                })
                .collect(),
            unchecked: c.is_unchecked(),
        }
    }

    /// A Rust error of static type `E`: level 0 is `E`, then its `source()` chain.
    pub fn of_error<E: StdError + 'static>(e: &'a E) -> Self {
        let mut t = Thrown {
            levels: vec![Level {
                name: Cow::Borrowed(std::any::type_name::<E>()),
                type_id: Some(TypeId::of::<E>()),
                error: Some(e),
            }],
            unchecked: true,
        };
        t.push_sources(e.source());
        t
    }

    /// A boxed Rust error (`Box<dyn Error>` and friends): level 0 is the boxed value.
    pub fn of_dyn(e: &'a (dyn StdError + 'static)) -> Self {
        let mut t = Thrown {
            levels: vec![Level {
                name: Cow::Borrowed("dyn std::error::Error"),
                type_id: None,
                error: Some(e),
            }],
            unchecked: true,
        };
        t.push_sources(e.source());
        t
    }

    /// Any other value of type `E` (not an error type): one level, the type itself.
    pub fn of_value<E: 'static>(_e: &'a E) -> Self {
        Thrown {
            levels: vec![Level {
                name: Cow::Borrowed(std::any::type_name::<E>()),
                type_id: Some(TypeId::of::<E>()),
                error: None,
            }],
            unchecked: true,
        }
    }

    fn push_sources(&mut self, mut src: Option<&'a (dyn StdError + 'static)>) {
        while let Some(s) = src {
            self.levels.push(Level {
                name: Cow::Borrowed("dyn std::error::Error"),
                type_id: None,
                error: Some(s),
            });
            src = s.source();
        }
    }
}

#[derive(Clone)]
enum Target {
    Pattern(String),
    Class(ExceptionClass),
    Type {
        id: TypeId,
        name: &'static str,
        probe: fn(&(dyn StdError + 'static)) -> bool,
    },
}

/// Spring: `RollbackRuleAttribute` (`rollback = true`) and `NoRollbackRuleAttribute`
/// (`rollback = false`).
#[derive(Clone)]
pub struct RollbackRule {
    target: Target,
    rollback: bool,
}

fn probe_is<R: StdError + 'static>(e: &(dyn StdError + 'static)) -> bool {
    e.is::<R>()
}

impl RollbackRule {
    /// Spring: `new RollbackRuleAttribute(String exceptionPattern)`; matches any level whose
    /// name contains the pattern.
    pub fn pattern(p: impl Into<String>) -> Result<Self, TransactionError> {
        let p = p.into();
        if p.trim().is_empty() {
            return Err(TransactionError::IllegalArgument(
                "'exceptionPattern' cannot be null or empty".into(),
            ));
        }
        Ok(RollbackRule {
            target: Target::Pattern(p),
            rollback: true,
        })
    }

    /// Spring: `new RollbackRuleAttribute(Class)` for a Java-modelled class.
    pub fn class(c: ExceptionClass) -> Result<Self, TransactionError> {
        if !c.is_throwable() {
            return Err(TransactionError::IllegalArgument(format!(
                "Cannot construct rollback rule from [{}]: it's not a Throwable",
                c.name
            )));
        }
        Ok(RollbackRule {
            target: Target::Class(c),
            rollback: true,
        })
    }

    /// Spring: `new RollbackRuleAttribute(Class)` for a Rust error type: matches when the
    /// thrown type is `R`, or a boxed error / `source()` level downcasts to `R`.
    pub fn of<R: StdError + 'static>() -> Self {
        RollbackRule {
            target: Target::Type {
                id: TypeId::of::<R>(),
                name: std::any::type_name::<R>(),
                probe: probe_is::<R>,
            },
            rollback: true,
        }
    }

    /// Turns this into a `NoRollbackRuleAttribute`.
    pub fn no_rollback(mut self) -> Self {
        self.rollback = false;
        self
    }

    /// Spring: `NoRollbackRuleAttribute(String)`.
    pub fn no_rollback_pattern(p: impl Into<String>) -> Result<Self, TransactionError> {
        Ok(Self::pattern(p)?.no_rollback())
    }

    /// Spring: `NoRollbackRuleAttribute(Class)`.
    pub fn no_rollback_class(c: ExceptionClass) -> Result<Self, TransactionError> {
        Ok(Self::class(c)?.no_rollback())
    }

    /// Spring: `NoRollbackRuleAttribute(Class)` for a Rust error type.
    pub fn no_rollback_of<R: StdError + 'static>() -> Self {
        Self::of::<R>().no_rollback()
    }

    /// Whether a match means roll back (`false` for a `NoRollbackRuleAttribute`).
    pub fn is_rollback(&self) -> bool {
        self.rollback
    }

    /// Spring: `getExceptionName`.
    pub fn exception_name(&self) -> &str {
        match &self.target {
            Target::Pattern(p) => p,
            Target::Class(c) => &c.name,
            Target::Type { name, .. } => name,
        }
    }

    /// Spring: `getDepth(Throwable)`: `-1` no match, `0` direct match, `n` match `n` levels up.
    pub fn depth(&self, t: &Thrown<'_>) -> i32 {
        for (i, level) in t.levels.iter().enumerate() {
            let hit = match &self.target {
                Target::Pattern(p) => level.name.contains(p.as_str()),
                Target::Class(c) => {
                    level.type_id.is_none() && level.error.is_none() && level.name == c.name
                }
                Target::Type { id, probe, .. } => {
                    level.type_id == Some(*id) || level.error.is_some_and(probe)
                }
            };
            if hit {
                return i as i32;
            }
        }
        -1
    }
}

impl PartialEq for RollbackRule {
    /// Spring compares the exception pattern (the class name for class rules) and the class.
    fn eq(&self, other: &Self) -> bool {
        self.rollback == other.rollback && self.exception_name() == other.exception_name()
    }
}

impl fmt::Debug for RollbackRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for RollbackRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let no = if self.rollback { "" } else { "No" };
        write!(
            f,
            "{no}RollbackRuleAttribute with pattern [{}]",
            self.exception_name()
        )
    }
}

/// Spring: `org.springframework.transaction.interceptor.RuleBasedTransactionAttribute`
/// (a `TransactionDefinition` plus rollback rules, qualifier and labels).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransactionAttribute {
    /// The definition (propagation, isolation, timeout, read-only, name).
    pub definition: TransactionDefinition,
    /// Rollback rules, in declaration order.
    pub rollback_rules: Vec<RollbackRule>,
    /// Spring: `@Transactional(transactionManager = "...")` / `getQualifier`.
    pub qualifier: Option<String>,
    /// Spring: `@Transactional(label = ...)`.
    pub labels: Vec<String>,
}

impl TransactionAttribute {
    /// Default attribute (`PROPAGATION_REQUIRED,ISOLATION_DEFAULT`, no rules).
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `new RuleBasedTransactionAttribute(propagation, rules)`.
    pub fn with_rules(definition: TransactionDefinition, rules: Vec<RollbackRule>) -> Self {
        TransactionAttribute {
            definition,
            rollback_rules: rules,
            ..Default::default()
        }
    }

    /// Spring: `RuleBasedTransactionAttribute#rollbackOn`: the matching rule with the
    /// smallest depth wins; with no match, the default rule applies (see the module docs).
    pub fn rollback_on(&self, t: &Thrown<'_>) -> bool {
        let mut winner: Option<&RollbackRule> = None;
        let mut deepest = i32::MAX;
        for rule in &self.rollback_rules {
            let d = rule.depth(t);
            if d >= 0 && d < deepest {
                deepest = d;
                winner = Some(rule);
            }
        }
        match winner {
            None => t.unchecked,
            Some(r) => r.is_rollback(),
        }
    }

    /// Spring: `TransactionAttributeEditor#setAsText`. `Ok(None)` for empty text.
    pub fn parse(text: &str) -> Result<Option<Self>, TransactionError> {
        if text.is_empty() {
            return Ok(None);
        }
        let mut attr = TransactionAttribute::new();
        for token in text.split(',') {
            let t = token.trim();
            if t.chars().any(char::is_whitespace) {
                return Err(TransactionError::IllegalArgument(format!(
                    "Transaction attribute token contains illegal whitespace: [{t}]"
                )));
            }
            if t.starts_with("PROPAGATION_") {
                attr.definition.set_propagation_behavior_name(t)?;
            } else if t.starts_with("ISOLATION_") {
                attr.definition.set_isolation_level_name(t)?;
            } else if let Some(v) = t.strip_prefix(PREFIX_TIMEOUT) {
                let secs: i32 = v.parse().map_err(|_| {
                    TransactionError::IllegalArgument(format!("Invalid timeout value [{v}]"))
                })?;
                attr.definition.set_timeout(secs)?;
            } else if t == READ_ONLY_MARKER {
                attr.definition.read_only = true;
            } else if let Some(p) = t.strip_prefix(PREFIX_COMMIT_RULE) {
                attr.rollback_rules
                    .push(RollbackRule::no_rollback_pattern(p)?);
            } else if let Some(p) = t.strip_prefix(PREFIX_ROLLBACK_RULE) {
                attr.rollback_rules.push(RollbackRule::pattern(p)?);
            } else {
                return Err(TransactionError::IllegalArgument(format!(
                    "Invalid transaction attribute token: [{t}]"
                )));
            }
        }
        Ok(Some(attr))
    }
}

impl fmt::Display for TransactionAttribute {
    /// Spring: `RuleBasedTransactionAttribute#toString` (parsable by [`Self::parse`]).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.definition)?;
        for r in &self.rollback_rules {
            let sign = if r.is_rollback() {
                PREFIX_ROLLBACK_RULE
            } else {
                PREFIX_COMMIT_RULE
            };
            write!(f, ",{sign}{}", r.exception_name())?;
        }
        Ok(())
    }
}

/// Autoref-specialised conversion of an error value to a [`Thrown`], used by the
/// `#[transactional]` expansion: `(&&&&Probe(&e)).thrown()` picks, in order,
/// `Box<dyn Error + Send + Sync>`, `Box<dyn Error>`, any `E: Error`, any
/// `E: AsRef<dyn Error + Send + Sync>` (e.g. `anyhow::Error`), and finally any type.
#[doc(hidden)]
pub struct Probe<'a, E>(pub &'a E);

impl<E> Clone for Probe<'_, E> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<E> Copy for Probe<'_, E> {}

#[doc(hidden)]
pub trait ProbeDynSendSync<'a> {
    fn thrown(self) -> Thrown<'a>;
}
impl<'a> ProbeDynSendSync<'a> for &&&&Probe<'a, Box<dyn StdError + Send + Sync>> {
    fn thrown(self) -> Thrown<'a> {
        Thrown::of_dyn(&**self.0)
    }
}

#[doc(hidden)]
pub trait ProbeDyn<'a> {
    fn thrown(self) -> Thrown<'a>;
}
impl<'a> ProbeDyn<'a> for &&&Probe<'a, Box<dyn StdError>> {
    fn thrown(self) -> Thrown<'a> {
        Thrown::of_dyn(&**self.0)
    }
}

#[doc(hidden)]
pub trait ProbeError<'a> {
    fn thrown(self) -> Thrown<'a>;
}
impl<'a, E: StdError + 'static> ProbeError<'a> for &&Probe<'a, E> {
    fn thrown(self) -> Thrown<'a> {
        Thrown::of_error(self.0)
    }
}

#[doc(hidden)]
pub trait ProbeAsRef<'a> {
    fn thrown(self) -> Thrown<'a>;
}
impl<'a, E: AsRef<dyn StdError + Send + Sync + 'static> + 'static> ProbeAsRef<'a>
    for &Probe<'a, E>
{
    fn thrown(self) -> Thrown<'a> {
        let inner: &'a (dyn StdError + Send + Sync + 'static) = self.0.as_ref();
        let mut t = Thrown::of_dyn(inner);
        t.levels.insert(
            0,
            Level {
                name: Cow::Borrowed(std::any::type_name::<E>()),
                type_id: Some(TypeId::of::<E>()),
                error: None,
            },
        );
        t
    }
}

#[doc(hidden)]
pub trait ProbeAny<'a> {
    fn thrown(self) -> Thrown<'a>;
}
impl<'a, E: 'static> ProbeAny<'a> for Probe<'a, E> {
    fn thrown(self) -> Thrown<'a> {
        Thrown::of_value(self.0)
    }
}
