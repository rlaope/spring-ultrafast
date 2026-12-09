use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use ultrafast_context::core::TypeKey;
use ultrafast_context::{BeanDefinition, DefaultListableBeanFactory, StandardEnvironment};

use crate::{
    BootError,
    condition_report::{ConditionReport, Negative, Outcome, Report},
};

/// What kind of application the translator inferred (or the launcher set explicitly).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WebApplication {
    #[default]
    None,
    Servlet,
    Reactive,
}

/// A resolved bean condition input. A type uses the definition's provided type views.
#[derive(Debug, Clone)]
pub enum BeanSelector {
    Name(String),
    Type(TypeKey),
    Annotation(String),
}

impl BeanSelector {
    pub fn of<T: ?Sized + 'static>() -> Self {
        Self::Type(TypeKey::of::<T>())
    }

    fn exists(&self, bf: &DefaultListableBeanFactory) -> bool {
        let names = match self {
            Self::Name(name) => return bf.contains_bean(name),
            Self::Type(key) => bf.get_bean_names_for_type_key(*key),
            Self::Annotation(name) => bf.get_bean_names_for_annotation(name),
        };
        names.iter().any(|name| {
            bf.get_bean_definition(name).map_or_else(
                |_| bf.contains_singleton(name),
                |def| def.autowire_candidate && def.default_candidate,
            )
        })
    }
}

#[derive(Debug, Clone)]
pub enum Condition {
    Classes(Vec<String>),
    MissingClasses(Vec<String>),
    Beans(Vec<BeanSelector>),
    MissingBeans(Vec<BeanSelector>),
    Property {
        names: Vec<String>,
        having_value: String,
        match_if_missing: bool,
    },
    /// `None` means any web application.
    Web(Option<WebApplication>),
    Resources(Vec<String>),
}

impl Condition {
    pub fn property(
        prefix: &str,
        names: impl IntoIterator<Item = impl AsRef<str>>,
        having_value: impl Into<String>,
        match_if_missing: bool,
    ) -> Self {
        let prefix = prefix.trim().trim_end_matches('.');
        Self::Property {
            names: names
                .into_iter()
                .map(|name| {
                    let name = name.as_ref();
                    if prefix.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{prefix}.{name}")
                    }
                })
                .collect(),
            having_value: having_value.into(),
            match_if_missing,
        }
    }

    fn outcome(&self, matched: bool) -> Outcome {
        let condition = match self {
            Self::Classes(_) | Self::MissingClasses(_) => "OnClassCondition",
            Self::Beans(_) | Self::MissingBeans(_) => "OnBeanCondition",
            Self::Property { .. } => "OnPropertyCondition",
            Self::Web(_) => "OnWebApplicationCondition",
            Self::Resources(_) => "OnResourceCondition",
        };
        let message = format!(
            "{self:?} {}",
            if matched { "matched" } else { "did not match" }
        );
        Outcome { condition, message }
    }

    fn matches(
        &self,
        plan: &Plan,
        env: &StandardEnvironment,
        bf: &DefaultListableBeanFactory,
    ) -> Result<bool, BootError> {
        Ok(match self {
            Self::Classes(names) => names.iter().all(|name| plan.classes.contains(name)),
            Self::MissingClasses(names) => names.iter().all(|name| !plan.classes.contains(name)),
            Self::Beans(selectors) => selectors.iter().all(|selector| selector.exists(bf)),
            Self::MissingBeans(selectors) => selectors.iter().all(|selector| !selector.exists(bf)),
            Self::Property {
                names,
                having_value,
                match_if_missing,
            } => {
                if names.is_empty() || names.iter().any(|n| n.is_empty() || n.ends_with('.')) {
                    return Err(BootError::Config(
                        "ConditionalOnProperty requires a nonempty name".into(),
                    ));
                }
                for name in names {
                    let matches = match env.get_property(name)? {
                        None => *match_if_missing,
                        Some(value) if having_value.is_empty() => {
                            !value.eq_ignore_ascii_case("false")
                        }
                        Some(value) => value.eq_ignore_ascii_case(having_value),
                    };
                    if !matches {
                        return Ok(false);
                    }
                }
                true
            }
            Self::Web(req) => req.map_or(plan.web != WebApplication::None, |kind| kind == plan.web),
            Self::Resources(names) => {
                for name in names {
                    if let Some(path) = name.strip_prefix("file:") {
                        if !Path::new(path).try_exists()? {
                            return Ok(false);
                        }
                    } else if let Some(path) = name.strip_prefix("classpath:") {
                        if !plan
                            .resources
                            .contains(Path::new(path.trim_start_matches('/')))
                        {
                            return Ok(false);
                        }
                    } else {
                        return Err(BootError::Config(format!(
                            "unsupported condition resource {name:?}"
                        )));
                    }
                }
                true
            }
        })
    }
}

type BuildValidation = Box<dyn Fn(&StandardEnvironment) -> Result<(), BootError> + Send + Sync>;

/// One link-time registered factory group. `define` produces definitions, not instances.
pub struct AutoConfiguration {
    name: String,
    order: i32,
    before: Vec<String>,
    after: Vec<String>,
    conditions: Vec<Condition>,
    validators: Vec<BuildValidation>,
    origin: Option<(String, usize)>,
    define: Box<dyn Fn() -> Vec<BeanDefinition> + Send + Sync>,
}

impl AutoConfiguration {
    pub fn new(
        name: impl Into<String>,
        define: impl Fn() -> Vec<BeanDefinition> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            order: 0,
            before: Vec::new(),
            after: Vec::new(),
            conditions: Vec::new(),
            validators: Vec::new(),
            origin: None,
            define: Box::new(define),
        }
    }
    /// The original source location supplied by the translator, not a generated Rust path.
    pub fn origin(mut self, source: impl Into<String>, line: usize) -> Self {
        self.origin = Some((source.into(), line));
        self
    }

    /// Register a pure preflight for an input that can be checked without creating a bean.
    pub fn validate_at_build(
        mut self,
        validate: impl Fn(&StandardEnvironment) -> Result<(), BootError> + Send + Sync + 'static,
    ) -> Self {
        self.validators.push(Box::new(validate));
        self
    }

    fn diagnostic(&self, error: BootError) -> BootError {
        if let Some((file, line)) = &self.origin {
            BootError::Config(crate::unsupported(
                "UF0100",
                &error.to_string(),
                file,
                *line,
            ))
        } else {
            error
        }
    }

    pub fn before(mut self, name: impl Into<String>) -> Self {
        self.before.push(name.into());
        self
    }
    pub fn after(mut self, name: impl Into<String>) -> Self {
        self.after.push(name.into());
        self
    }
    pub fn order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }
    pub fn when(mut self, condition: Condition) -> Self {
        self.conditions.push(condition);
        self
    }
}

/// Auto-configuration input captured from attributed classes and resource lookup.
#[derive(Default)]
pub struct Plan {
    configurations: Vec<AutoConfiguration>,
    classes: BTreeSet<String>,
    resources: BTreeSet<PathBuf>,
    excluded: BTreeSet<String>,
    web: WebApplication,
    report: ConditionReport,
}

impl Plan {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn configuration(mut self, config: AutoConfiguration) -> Self {
        self.configurations.push(config);
        self
    }
    pub fn classpath(mut self, classes: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.classes.extend(classes.into_iter().map(Into::into));
        self
    }
    pub fn resources(mut self, resources: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        self.resources.extend(resources.into_iter().map(Into::into));
        self
    }
    pub fn exclude(mut self, name: impl Into<String>) -> Self {
        self.excluded.insert(name.into());
        self
    }
    pub fn web(mut self, web: WebApplication) -> Self {
        self.web = web;
        self
    }
    pub fn web_application(&self) -> WebApplication {
        self.web
    }

    pub fn condition_report(&self) -> ConditionReport {
        self.report.clone()
    }

    pub fn ordered_names(&self) -> Result<Vec<&str>, BootError> {
        Ok(self
            .ordered()?
            .into_iter()
            .map(|cfg| cfg.name.as_str())
            .collect())
    }

    fn ordered(&self) -> Result<Vec<&AutoConfiguration>, BootError> {
        let mut ordered: Vec<_> = self
            .configurations
            .iter()
            .filter(|c| !self.excluded.contains(&c.name))
            .collect();
        ordered.sort_by_key(|c| (c.order, c.name.as_str()));
        let mut indices = BTreeMap::new();
        for (i, cfg) in ordered.iter().enumerate() {
            if indices.insert(cfg.name.as_str(), i).is_some() {
                return Err(BootError::Config(format!(
                    "duplicate auto-configuration {}",
                    cfg.name
                )));
            }
        }
        let mut deps = vec![BTreeSet::new(); ordered.len()];
        for (i, cfg) in ordered.iter().enumerate() {
            for after in &cfg.after {
                if let Some(&j) = indices.get(after.as_str()) {
                    deps[i].insert(j);
                }
            }
            for before in &cfg.before {
                if let Some(&j) = indices.get(before.as_str()) {
                    deps[j].insert(i);
                }
            }
        }
        let mut sorter = Sorter {
            deps,
            state: vec![0; ordered.len()],
            result: Vec::new(),
            configs: &ordered,
        };
        for i in 0..ordered.len() {
            sorter.visit(i)?;
        }
        Ok(sorter.result.into_iter().map(|i| ordered[i]).collect())
    }

    /// Evaluate the build-time snapshot. The caller supplies a fresh factory seeded with
    /// user definitions, not the live context. No singleton is created here.
    pub fn evaluate_build(
        &self,
        env: &StandardEnvironment,
        factory: &DefaultListableBeanFactory,
    ) -> Result<Vec<String>, BootError> {
        self.select(env, factory, true)
    }

    pub(crate) fn apply(
        &self,
        env: &StandardEnvironment,
        factory: &DefaultListableBeanFactory,
    ) -> Result<Vec<String>, BootError> {
        self.select(env, factory, false)
    }

    fn select(
        &self,
        env: &StandardEnvironment,
        factory: &DefaultListableBeanFactory,
        build: bool,
    ) -> Result<Vec<String>, BootError> {
        let mut selected = Vec::new();
        let exclude = env.get_property_or("spring.autoconfigure.exclude", "")?;
        let mut report = Report {
            exclusions: self
                .excluded
                .iter()
                .cloned()
                .chain(
                    exclude
                        .split(',')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned),
                )
                .collect(),
            ..Report::default()
        };
        'config: for cfg in self.ordered()? {
            if exclude
                .split(',')
                .map(str::trim)
                .any(|name| name == cfg.name)
            {
                continue;
            }
            let mut outcomes = Vec::new();
            for condition in &cfg.conditions {
                let matched = condition
                    .matches(self, env, factory)
                    .map_err(|error| if build { cfg.diagnostic(error) } else { error })?;
                if !matched {
                    if !build {
                        report.negative_matches.insert(
                            cfg.name.clone(),
                            Negative {
                                not_matched: vec![condition.outcome(false)],
                                matched: outcomes,
                            },
                        );
                    }
                    continue 'config;
                }
                if !build {
                    outcomes.push(condition.outcome(true));
                }
            }
            if !build {
                if outcomes.is_empty() {
                    report.unconditional_classes.push(cfg.name.clone());
                } else {
                    report.positive_matches.insert(cfg.name.clone(), outcomes);
                }
            }
            for validate in &cfg.validators {
                validate(env).map_err(|error| if build { cfg.diagnostic(error) } else { error })?;
            }
            for def in (cfg.define)() {
                if ultrafast_context::ProfileCondition::accepts(&def, env)? {
                    factory.register_bean_definition(def)?;
                }
            }
            selected.push(cfg.name.clone());
        }
        if !build {
            self.report.store(report)?;
        }
        Ok(selected)
    }
}

struct Sorter<'a> {
    deps: Vec<BTreeSet<usize>>,
    state: Vec<u8>,
    result: Vec<usize>,
    configs: &'a [&'a AutoConfiguration],
}

impl Sorter<'_> {
    fn visit(&mut self, i: usize) -> Result<(), BootError> {
        if self.state[i] == 2 {
            return Ok(());
        }
        self.state[i] = 1;
        // Visit in Boot's initial sort order rather than registration or edge order.
        let deps: Vec<_> = self.deps[i].iter().copied().collect();
        for j in deps {
            if self.state[j] == 1 {
                return Err(BootError::Config(format!(
                    "AutoConfigure cycle detected between {} and {}",
                    self.configs[i].name, self.configs[j].name
                )));
            }
            self.visit(j)?;
        }
        self.state[i] = 2;
        self.result.push(i);
        Ok(())
    }
}

pub(crate) type Configure = Box<
    dyn FnOnce(
            ultrafast_context::ApplicationContextBuilder,
        ) -> Result<ultrafast_context::ApplicationContextBuilder, BootError>
        + Send,
>;

pub(crate) fn apply_plan(
    plan: Plan,
    env: Arc<StandardEnvironment>,
    builder: ultrafast_context::ApplicationContextBuilder,
) -> ultrafast_context::ApplicationContextBuilder {
    builder.customize(move |factory| {
        plan.apply(&env, factory)
            .map_err(|e| ultrafast_context::BeansError::User(Box::new(e)))?;
        Ok(())
    })
}
