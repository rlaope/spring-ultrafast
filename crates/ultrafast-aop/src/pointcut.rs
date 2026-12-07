//! The pointcut language (a Rust-flavoured subset of AspectJ's), shared by the
//! runtime crate (`ultrafast-aop`, which owns this file) and the compile-time weaver
//! (`ultrafast-aop-macros`, which includes it with `#[path]`).
//!
//! Supported designators:
//! - `execution([pub] RET DECLARING.NAME(PARAMS))`: RET is `*`, `void`/`()` or a type;
//!   DECLARING.NAME is a path whose segments are separated by `.` or `::`, where `*` matches
//!   one segment (or part of one: `*Service`, `get*`) and `..` matches any number of
//!   segments; PARAMS is `..` (any), empty, or a comma list of types/`*`/`..`. The
//!   declaring path of a method is `crate::module::Type`, of a free function
//!   `crate::module`.
//! - `within(TYPE_PATTERN)` and `within(@annotation_pattern *)`.
//! - `this(Type)` / `target(Type)`: the declaring type (there are no proxies, so both mean
//!   the same thing).
//! - `args(T1, .., Tn)`: matched against the declared parameter types at compile time.
//! - `@annotation(name)`: an attribute on the method; `@within(name)`: an attribute on the
//!   impl block or type. Names match on the last path segment or the full path.
//! - `&&`, `||`, `!`, `and`, `or`, `not`, parentheses, and references to named pointcuts
//!   (`service_layer()`), resolved by the caller.

use std::fmt;

/// What a pointcut is matched against: one method (or free function), described
/// statically. Spring: the `Method` + target `Class` passed to `MethodMatcher#matches`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodSignature {
    /// Crate name and module path, e.g. `["shop", "service", "orders"]`.
    pub module_path: Vec<String>,
    /// The `impl` self type (`None` for a free function).
    pub declaring_type: Option<String>,
    /// Method name.
    pub name: String,
    /// Parameter types as written (receiver excluded), normalized with [`normalize_type`].
    pub param_types: Vec<String>,
    /// Return type as written (`()` when omitted), normalized.
    pub return_type: String,
    /// Whether the method is `pub` (any `pub(..)` counts).
    pub is_pub: bool,
    /// Attribute names on the method (full paths as written, e.g. `transactional`,
    /// `my::marker`).
    pub annotations: Vec<String>,
    /// Attribute names on the impl block / type.
    pub type_annotations: Vec<String>,
}

impl MethodSignature {
    /// Path segments of the declaring type: module path plus the type name.
    pub fn declaring_path(&self) -> Vec<String> {
        let mut p = self.module_path.clone();
        if let Some(t) = &self.declaring_type {
            p.push(base_type_name(t).to_string());
        }
        p
    }

    /// `module::Type.method` for messages.
    pub fn display_name(&self) -> String {
        format!("{}.{}", self.declaring_path().join("::"), self.name)
    }
}

/// Removes whitespace and leading `&`/`mut` noise so `& 'a str` and `&str` compare equal.
pub fn normalize_type(t: &str) -> String {
    let mut s: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    for (from, to) in [
        ("& ", "&"),
        (" <", "<"),
        ("< ", "<"),
        (" >", ">"),
        (" ,", ","),
        (", ", ","),
        (" ::", "::"),
        (":: ", "::"),
    ] {
        while s.contains(from) {
            s = s.replace(from, to);
        }
    }
    // Drop lifetimes: `&'a str` -> `&str`.
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            while let Some(&n) = chars.peek() {
                if n.is_alphanumeric() || n == '_' {
                    chars.next();
                } else {
                    break;
                }
            }
            while chars.peek() == Some(&' ') {
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn base_type_name(t: &str) -> &str {
    let t = t.split('<').next().unwrap_or(t);
    t.rsplit("::").next().unwrap_or(t).trim()
}

/// A parse error, with the Spring/AspectJ-style message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointcutError(pub String);

impl fmt::Display for PointcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IllegalArgumentException: {}", self.0)
    }
}

impl std::error::Error for PointcutError {}

/// A path pattern element.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seg {
    /// `..`: zero or more segments.
    Any,
    /// A segment glob (`*`, `get*`, `Service`).
    Glob(String),
}

/// A type pattern: `*`, `..` (in parameter lists), or a type glob.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TypePat {
    Star,
    Ellipsis,
    Named(String),
}

/// One parsed designator or combination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pointcut {
    /// `execution(...)`.
    Execution {
        /// `pub`/`public` required.
        public: bool,
        ret: String,
        decl: Vec<String>,
        name: String,
        params: Vec<String>,
    },
    /// `within(pattern)`.
    Within(Vec<String>),
    /// `within(@ann *)`.
    WithinAnnotated(String),
    /// `this(T)` / `target(T)`.
    ThisOrTarget(String),
    /// `args(..)`.
    Args(Vec<String>),
    /// `@annotation(x)`.
    Annotation(String),
    /// `@within(x)`.
    AtWithin(String),
    /// Reference to a named pointcut.
    Reference(String),
    /// `a && b`.
    And(Box<Pointcut>, Box<Pointcut>),
    /// `a || b`.
    Or(Box<Pointcut>, Box<Pointcut>),
    /// `!a`.
    Not(Box<Pointcut>),
}

// ------------------------------------------------------------------------------- parsing

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && (self.s[self.i] as char).is_whitespace() {
            self.i += 1;
        }
    }
    fn peek_str(&mut self, t: &str) -> bool {
        self.ws();
        self.src[self.i..].starts_with(t)
    }
    fn eat(&mut self, t: &str) -> bool {
        if self.peek_str(t) {
            self.i += t.len();
            true
        } else {
            false
        }
    }
    fn eat_word(&mut self, w: &str) -> bool {
        self.ws();
        if let Some(after) = self.src[self.i..].strip_prefix(w) {
            if after
                .chars()
                .next()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
            {
                self.i += w.len();
                return true;
            }
        }
        false
    }
    fn err<T>(&self, msg: &str) -> Result<T, PointcutError> {
        Err(PointcutError(format!(
            "Pointcut is not well-formed: {msg} at character position {} in '{}'",
            self.i, self.src
        )))
    }
    fn ident(&mut self) -> Option<String> {
        self.ws();
        let start = self.i;
        while self.i < self.s.len() {
            let c = self.s[self.i] as char;
            if c.is_alphanumeric() || c == '_' || c == '@' && self.i == start {
                self.i += 1;
            } else {
                break;
            }
        }
        (self.i > start).then(|| self.src[start..self.i].to_string())
    }
    /// Raw text up to the matching close paren of an already-consumed `(`.
    fn balanced(&mut self) -> Result<String, PointcutError> {
        let start = self.i;
        let mut depth = 1usize;
        while self.i < self.s.len() {
            match self.s[self.i] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        let inner = self.src[start..self.i].to_string();
                        self.i += 1;
                        return Ok(inner);
                    }
                }
                _ => {}
            }
            self.i += 1;
        }
        self.err("missing ')'")
    }

    fn or(&mut self) -> Result<Pointcut, PointcutError> {
        let mut l = self.and()?;
        loop {
            if self.eat("||") || self.eat_word("or") {
                let r = self.and()?;
                l = Pointcut::Or(Box::new(l), Box::new(r));
            } else {
                return Ok(l);
            }
        }
    }
    fn and(&mut self) -> Result<Pointcut, PointcutError> {
        let mut l = self.unary()?;
        loop {
            if self.eat("&&") || self.eat_word("and") {
                let r = self.unary()?;
                l = Pointcut::And(Box::new(l), Box::new(r));
            } else {
                return Ok(l);
            }
        }
    }
    fn unary(&mut self) -> Result<Pointcut, PointcutError> {
        if self.eat("!") || self.eat_word("not") {
            return Ok(Pointcut::Not(Box::new(self.unary()?)));
        }
        if self.eat("(") {
            let p = self.or()?;
            if !self.eat(")") {
                return self.err("missing ')'");
            }
            return Ok(p);
        }
        let Some(word) = self.ident() else {
            return self.err("expected a pointcut designator");
        };
        if !self.eat("(") {
            return self.err(&format!("expected '(' after '{word}'"));
        }
        let inner = self.balanced()?;
        let inner = inner.trim();
        let one = |s: &str| s.trim().trim_start_matches('@').to_string();
        Ok(match word.as_str() {
            "execution" => parse_execution(inner).map_err(|m| {
                PointcutError(format!(
                    "Pointcut is not well-formed: {m} in '{}'",
                    self.src
                ))
            })?,
            "within" => {
                if let Some(rest) = inner.strip_prefix('@') {
                    let rest = rest.trim();
                    let ann = rest
                        .strip_suffix('*')
                        .map(str::trim)
                        .unwrap_or(rest)
                        .trim_start_matches('(')
                        .trim_end_matches(')')
                        .to_string();
                    Pointcut::WithinAnnotated(ann)
                } else {
                    Pointcut::Within(split_path(inner))
                }
            }
            "this" | "target" => Pointcut::ThisOrTarget(one(inner)),
            "args" => Pointcut::Args(split_params(inner)),
            "@annotation" => Pointcut::Annotation(one(inner)),
            "@within" => Pointcut::AtWithin(one(inner)),
            "call"
            | "get"
            | "set"
            | "handler"
            | "initialization"
            | "preinitialization"
            | "staticinitialization"
            | "cflow"
            | "cflowbelow"
            | "adviceexecution"
            | "withincode"
            | "@args"
            | "@target"
            | "@this"
            | "bean" => {
                return Err(PointcutError(format!(
                    "Unsupported pointcut primitive '{word}': only execution, within, this, \
                     target, args, @annotation and @within are supported"
                )));
            }
            other if inner.is_empty() => Pointcut::Reference(other.to_string()),
            other => {
                return Err(PointcutError(format!(
                    "Unsupported pointcut primitive '{other}'"
                )));
            }
        })
    }
}

fn split_path(p: &str) -> Vec<String> {
    // `a.b..c` / `a::b::..::c`: `..` (between dots) is its own element.
    let p = p.trim().replace("::", ".");
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = p.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '.' {
            if i + 1 < chars.len() && chars[i + 1] == '.' {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                out.push("..".to_string());
                i += 2;
                continue;
            }
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(chars[i]);
        }
        i += 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn split_params(p: &str) -> Vec<String> {
    let p = p.trim();
    if p.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in p.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(normalize_type(cur.trim()));
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(normalize_type(cur.trim()));
    out
}

fn parse_execution(inner: &str) -> Result<Pointcut, String> {
    let open = inner
        .rfind('(')
        .ok_or("expected '(' in execution pattern")?;
    if !inner.ends_with(')') {
        return Err("expected ')' at the end of the execution pattern".into());
    }
    let params = split_params(&inner[open + 1..inner.len() - 1]);
    let head = inner[..open].trim();
    let mut words: Vec<&str> = head.split_whitespace().collect();
    if words.is_empty() {
        return Err("missing method name pattern".into());
    }
    let mut public = false;
    while matches!(words.first(), Some(&"pub") | Some(&"public")) {
        public = true;
        words.remove(0);
    }
    if words.len() < 2 {
        return Err(format!("expected 'RETURN_TYPE NAME(..)', found '{head}'"));
    }
    let path = words.pop().unwrap();
    let ret = normalize_type(&words.join(" "));
    let mut segs = split_path(path);
    let name = segs.pop().ok_or("missing method name")?;
    if name == ".." {
        return Err("method name pattern cannot be '..'".into());
    }
    Ok(Pointcut::Execution {
        public,
        ret,
        decl: segs,
        name,
        params,
    })
}

impl Pointcut {
    /// Parses an expression. `and`/`or`/`not` are accepted for `&&`/`||`/`!` (Spring's
    /// XML-friendly substitution).
    pub fn parse(expr: &str) -> Result<Pointcut, PointcutError> {
        let mut p = Parser {
            s: expr.as_bytes(),
            src: expr,
            i: 0,
        };
        let r = p.or()?;
        p.ws();
        if p.i != expr.len() {
            return p.err("unexpected trailing input");
        }
        Ok(r)
    }

    /// Names of the pointcuts this expression references.
    pub fn references(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.collect_refs(&mut out);
        out
    }

    fn collect_refs(&self, out: &mut Vec<String>) {
        match self {
            Pointcut::Reference(n) => out.push(n.clone()),
            Pointcut::And(a, b) | Pointcut::Or(a, b) => {
                a.collect_refs(out);
                b.collect_refs(out);
            }
            Pointcut::Not(a) => a.collect_refs(out),
            _ => {}
        }
    }

    /// Replaces references with the named pointcuts' bodies.
    pub fn resolve(
        self,
        lookup: &dyn Fn(&str) -> Option<Pointcut>,
        depth: usize,
    ) -> Result<Pointcut, PointcutError> {
        if depth > 32 {
            return Err(PointcutError("Pointcut references form a cycle".into()));
        }
        Ok(match self {
            Pointcut::Reference(n) => lookup(&n)
                .ok_or_else(|| PointcutError(format!("Unknown pointcut reference '{n}()'")))?
                .resolve(lookup, depth + 1)?,
            Pointcut::And(a, b) => Pointcut::And(
                Box::new(a.resolve(lookup, depth)?),
                Box::new(b.resolve(lookup, depth)?),
            ),
            Pointcut::Or(a, b) => Pointcut::Or(
                Box::new(a.resolve(lookup, depth)?),
                Box::new(b.resolve(lookup, depth)?),
            ),
            Pointcut::Not(a) => Pointcut::Not(Box::new(a.resolve(lookup, depth)?)),
            other => other,
        })
    }

    /// Whether the method matches. Unresolved references never match.
    pub fn matches(&self, m: &MethodSignature) -> bool {
        match self {
            Pointcut::Execution {
                public,
                ret,
                decl,
                name,
                params,
            } => {
                (!public || m.is_pub)
                    && type_matches(ret, &m.return_type)
                    && glob(name, &m.name)
                    && path_matches(decl, &m.declaring_path())
                    && params_match(params, &m.param_types)
            }
            Pointcut::Within(p) => {
                let mut path = m.declaring_path();
                // `within(a.b.*)` matches types in a.b; `within(a.b.Type)` the type itself.
                path_matches(p, &path) || {
                    path.pop();
                    m.declaring_type.is_none() && path_matches(p, &m.module_path)
                }
            }
            Pointcut::WithinAnnotated(a) => m.type_annotations.iter().any(|x| ann_matches(a, x)),
            Pointcut::ThisOrTarget(t) => m.declaring_type.as_deref().is_some_and(|d| {
                let segs = split_path(t);
                path_matches(&segs, &m.declaring_path()) || base_type_name(d) == base_type_name(t)
            }),
            Pointcut::Args(p) => params_match(p, &m.param_types),
            Pointcut::Annotation(a) => m.annotations.iter().any(|x| ann_matches(a, x)),
            Pointcut::AtWithin(a) => m.type_annotations.iter().any(|x| ann_matches(a, x)),
            Pointcut::Reference(_) => false,
            Pointcut::And(a, b) => a.matches(m) && b.matches(m),
            Pointcut::Or(a, b) => a.matches(m) || b.matches(m),
            Pointcut::Not(a) => !a.matches(m),
        }
    }
}

impl fmt::Display for Pointcut {
    /// The canonical expression (`and`/`or`/`not` printed as `&&`/`||`/`!`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Pointcut::Execution {
                public,
                ret,
                decl,
                name,
                params,
            } => {
                let mut path = decl.join(".").replace("....", "..").replace("...", "..");
                if !path.is_empty() {
                    path.push('.');
                }
                let path = path.replace("...", "..");
                write!(
                    f,
                    "execution({}{} {}{}({}))",
                    if *public { "public " } else { "" },
                    ret,
                    path,
                    name,
                    params.join(", ")
                )
            }
            Pointcut::Within(p) => write!(f, "within({})", p.join(".")),
            Pointcut::WithinAnnotated(a) => write!(f, "within(@{a} *)"),
            Pointcut::ThisOrTarget(t) => write!(f, "this({t})"),
            Pointcut::Args(a) => write!(f, "args({})", a.join(", ")),
            Pointcut::Annotation(a) => write!(f, "@annotation({a})"),
            Pointcut::AtWithin(a) => write!(f, "@within({a})"),
            Pointcut::Reference(r) => write!(f, "{r}()"),
            Pointcut::And(a, b) => write!(f, "{a} && {b}"),
            Pointcut::Or(a, b) => write!(f, "({a} || {b})"),
            Pointcut::Not(a) => write!(f, "!{a}"),
        }
    }
}

// ------------------------------------------------------------------------------ matching

/// Simple glob: `*` matches any run of characters.
pub fn glob(pat: &str, s: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = s.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] != '*' && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn to_segs(p: &[String]) -> Vec<Seg> {
    p.iter()
        .map(|s| {
            if s == ".." {
                Seg::Any
            } else {
                Seg::Glob(s.clone())
            }
        })
        .collect()
}

fn segs_match(p: &[Seg], s: &[String]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(Seg::Any) => (0..=s.len()).any(|k| segs_match(&p[1..], &s[k..])),
        Some(Seg::Glob(g)) => !s.is_empty() && glob(g, &s[0]) && segs_match(&p[1..], &s[1..]),
    }
}

/// Declaring-path match. An empty pattern matches anything (`execution(* *(..))`). A
/// pattern that does not start with `..` or the crate name may match the end of the path
/// (AspectJ resolves simple type names through imports; here a pattern like
/// `service.OrderService` matches `shop::service::OrderService`).
fn path_matches(pat: &[String], path: &[String]) -> bool {
    if pat.is_empty() {
        return true;
    }
    let p = to_segs(pat);
    if segs_match(&p, path) {
        return true;
    }
    // Leading `crate` stands for the crate's own name.
    if pat[0] == "crate" && !path.is_empty() {
        let mut p2 = vec![Seg::Glob(path[0].clone())];
        p2.extend(p[1..].iter().cloned());
        return segs_match(&p2, path);
    }
    // Suffix match: implicit leading `..`.
    let mut p2 = vec![Seg::Any];
    p2.extend(p);
    segs_match(&p2, path)
}

fn type_pat(s: &str) -> TypePat {
    match s {
        "*" => TypePat::Star,
        ".." => TypePat::Ellipsis,
        other => TypePat::Named(other.to_string()),
    }
}

/// Type match: `*` anything; `void` = `()`; otherwise equal after normalization, or equal
/// last path segment (`String` matches `std::string::String`), or a glob.
fn type_matches(pat: &str, actual: &str) -> bool {
    let pat = normalize_type(pat);
    let actual = normalize_type(actual);
    match pat.as_str() {
        "*" => true,
        "void" | "()" => actual == "()",
        _ => {
            if pat == actual {
                return true;
            }
            let short = |t: &str| -> String {
                // Strip module paths inside the type: `std::vec::Vec<crate::A>` -> `Vec<A>`.
                let mut out = String::new();
                let mut word = String::new();
                for c in t.chars() {
                    if c.is_alphanumeric() || c == '_' || c == ':' {
                        word.push(c);
                    } else {
                        out.push_str(word.rsplit("::").next().unwrap_or(&word));
                        word.clear();
                        out.push(c);
                    }
                }
                out.push_str(word.rsplit("::").next().unwrap_or(&word));
                out.replace('.', "::")
            };
            let (sp, sa) = (short(&pat.replace('.', "::")), short(&actual));
            sp == sa || glob(&sp, &sa)
        }
    }
}

fn params_match(pats: &[String], actual: &[String]) -> bool {
    let p: Vec<TypePat> = pats.iter().map(|s| type_pat(s)).collect();
    fn go(p: &[TypePat], a: &[String]) -> bool {
        match p.first() {
            None => a.is_empty(),
            Some(TypePat::Ellipsis) => (0..=a.len()).any(|k| go(&p[1..], &a[k..])),
            Some(TypePat::Star) => !a.is_empty() && go(&p[1..], &a[1..]),
            Some(TypePat::Named(n)) => {
                if let Some(elem) = n.strip_suffix("...") {
                    // Java varargs `Object...` = a trailing slice parameter.
                    return a.len() == 1
                        && (type_matches(&format!("&[{elem}]"), &a[0])
                            || type_matches(&format!("Vec<{elem}>"), &a[0])
                            || elem == "Object"
                                && (a[0].starts_with("&[") || a[0].starts_with("Vec<")));
                }
                !a.is_empty() && type_matches(n, &a[0]) && go(&p[1..], &a[1..])
            }
        }
    }
    go(&p, actual)
}

fn ann_matches(pat: &str, actual: &str) -> bool {
    let pat = pat.replace(' ', "");
    let actual = actual.replace(' ', "").replace("::", ".");
    let pat_dots = pat.replace("::", ".");
    if pat_dots == actual || glob(&pat_dots, &actual) {
        return true;
    }
    // Package wildcards: `@(test.annotation..*)`, `@(test.annotation.transaction.*)`.
    if pat_dots.contains('*') || pat_dots.contains("..") {
        let p = to_segs(&split_path(&pat_dots));
        return segs_match(&p, &split_path(&actual));
    }
    // `test.annotation.transaction.Tx` vs `#[Tx]` (imported name): compare last segments.
    let last = |s: &str| s.rsplit('.').next().unwrap_or(s).to_string();
    last(&pat_dots) == last(&actual)
}
