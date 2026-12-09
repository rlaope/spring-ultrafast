//! Native Thymeleaf HTML rendering and the Spring dialect.
mod expr;
mod form_escapes;
mod html;
#[cfg(test)]
mod link_tests;
mod render;
pub mod spring;
mod utility;

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    sync::{Arc, RwLock},
};
pub use ultrafast_expression::{SpelObject, Value};

#[derive(Debug)]
pub enum Error {
    Unsupported {
        source: String,
        line: usize,
        what: String,
    },
    Render {
        source: String,
        line: usize,
        what: String,
    },
    MissingTemplate(String),
    Cache,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { source, line, what } => {
                f.write_str(&ultrafast_boot::unsupported("UF0110", what, source, *line))
            }
            Self::Render { source, line, what } => {
                write!(f, "Thymeleaf at {source}:{line}: {what}")
            }
            Self::MissingTemplate(name) => write!(f, "Thymeleaf template not found: {name}"),
            Self::Cache => f.write_str("Thymeleaf template cache lock poisoned"),
        }
    }
}
impl std::error::Error for Error {}

pub(crate) type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone)]
pub struct FieldError {
    pub field: Option<String>,
    pub message: String,
    pub rejected_value: Option<Value>,
    codes: Vec<String>,
    require_message: bool,
}
impl FieldError {
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: Some(field.into()),
            message: message.into(),
            rejected_value: None,
            codes: Vec::new(),
            require_message: false,
        }
    }
    pub fn global(message: impl Into<String>) -> Self {
        Self {
            field: None,
            message: message.into(),
            rejected_value: None,
            codes: Vec::new(),
            require_message: false,
        }
    }
    /// Keep Spring's ordered field codes unresolved until the view's locale is known.
    pub fn with_codes(mut self, codes: Vec<String>, default: Option<String>) -> Self {
        self.codes = codes;
        self.require_message = default.is_none();
        self.message = default.unwrap_or_default();
        self
    }

    pub(crate) fn resolve_message(
        &self,
        lookup: &MessageLookup,
        locale: &str,
    ) -> std::result::Result<String, String> {
        if let Some(message) = self.codes.iter().find_map(|key| lookup(key, locale, &[])) {
            Ok(message)
        } else if self.require_message {
            Err(format!(
                "No message found for codes {:?} for locale '{locale}'",
                self.codes
            ))
        } else {
            Ok(self.message.clone())
        }
    }
    pub fn rejected(mut self, value: Value) -> Self {
        self.rejected_value = Some(value);
        self
    }
}
#[derive(Debug, Clone, Default)]
pub struct Binding {
    pub errors: Vec<FieldError>,
}
impl Binding {
    pub(crate) fn matching<'a>(
        &'a self,
        field: &'a str,
    ) -> impl Iterator<Item = &'a FieldError> + 'a {
        self.errors.iter().filter(move |e| match field {
            "*" | "all" => true,
            "global" => e.field.is_none(),
            _ => e.field.as_deref() == Some(field),
        })
    }
}

pub type MessageLookup = dyn Fn(&str, &str, &[String]) -> Option<String> + Send + Sync;
#[derive(Clone)]
pub struct Model {
    vars: BTreeMap<String, Value>,
    bindings: BTreeMap<String, Binding>,
    context_path: String,
    url_session: Option<String>,
    locale: String,
    messages: Arc<MessageLookup>,
}
impl Default for Model {
    fn default() -> Self {
        Self {
            vars: BTreeMap::new(),
            bindings: BTreeMap::new(),
            context_path: String::new(),
            url_session: None,
            locale: "en".into(),
            messages: Arc::new(|_, _, _| None),
        }
    }
}
impl Model {
    pub fn with(mut self, name: impl Into<String>, value: Value) -> Self {
        self.vars.insert(name.into(), value);
        self
    }
    pub fn with_binding(mut self, name: impl Into<String>, binding: Binding) -> Self {
        self.bindings.insert(name.into(), binding);
        self
    }
    pub fn context_path(mut self, path: impl Into<String>) -> Self {
        self.context_path = path.into();
        self
    }
    /// Apply servlet URL rewriting to same-context links while tracking a session by URL.
    pub fn url_session(mut self, id: &str) -> Self {
        self.url_session = Some(id.to_owned());
        self
    }
    pub fn locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = locale.into();
        self
    }
    pub fn messages(mut self, lookup: Arc<MessageLookup>) -> Self {
        self.messages = lookup;
        self
    }
}

/// Resource names are classpath-relative (for example `templates/welcome.html`).
#[derive(Debug, Clone, Default)]
pub struct Resources {
    templates: BTreeMap<String, Arc<str>>,
    resource_urls: BTreeMap<String, String>,
}
impl Resources {
    pub fn packaged(mut self, name: impl Into<String>, html: impl Into<Arc<str>>) -> Self {
        self.templates.insert(name.into(), html.into());
        self
    }

    /// Canonical public URLs supplied by the context's resource handler chain.
    pub fn resource_urls(mut self, urls: BTreeMap<String, String>) -> Self {
        self.resource_urls = urls;
        self
    }

    fn rewrite_url(&self, href: String) -> String {
        let (path, suffix) = href.split_at(href.find(['?', '#']).unwrap_or(href.len()));
        match self.resource_urls.get(path) {
            Some(url) => format!("{url}{suffix}"),
            None => href,
        }
    }
}

pub struct Engine {
    resources: Resources,
    prefix: String,
    suffix: String,
    cache: bool,
    templates: RwLock<HashMap<String, Arc<html::Template>>>,
}
impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}
impl Engine {
    pub fn new() -> Self {
        Self::with_resources(Resources::default())
    }
    pub fn with_resources(resources: Resources) -> Self {
        Self {
            resources,
            prefix: "templates/".into(),
            suffix: ".html".into(),
            cache: true,
            templates: RwLock::new(HashMap::new()),
        }
    }
    pub fn cache(mut self, enabled: bool) -> Self {
        self.cache = enabled;
        self
    }
    pub fn resolver(mut self, prefix: impl Into<String>, suffix: impl Into<String>) -> Self {
        let prefix = prefix.into();
        self.prefix = prefix
            .strip_prefix("classpath:/")
            .or_else(|| prefix.strip_prefix("classpath:"))
            .unwrap_or(&prefix)
            .to_owned();
        self.suffix = suffix.into();
        self
    }
    fn path(&self, name: &str) -> String {
        if !self.suffix.is_empty() && name.ends_with(&self.suffix) {
            format!("{}{name}", self.prefix)
        } else {
            format!("{}{name}{}", self.prefix, self.suffix)
        }
    }
    pub fn contains(&self, name: &str) -> bool {
        self.resources.templates.contains_key(&self.path(name))
    }
    pub fn check_html(&self, source: &str, html: &str) -> Result<()> {
        html::Template::parse(source, html).map(|_| ())
    }
    pub fn preflight(&self) -> Result<()> {
        for (path, source) in &self.resources.templates {
            if path.starts_with(&self.prefix) && path.ends_with(&self.suffix) {
                self.check_html(path, source)?;
            }
        }
        Ok(())
    }
    fn load(&self, name: &str) -> Result<Arc<html::Template>> {
        let path = self.path(name);
        if self.cache
            && let Some(found) = self.templates.read().map_err(|_| Error::Cache)?.get(&path)
        {
            return Ok(Arc::clone(found));
        }
        let source = self
            .resources
            .templates
            .get(&path)
            .ok_or_else(|| Error::MissingTemplate(name.into()))?;
        let parsed = Arc::new(html::Template::parse(&path, source)?);
        if !self.cache {
            return Ok(parsed);
        }
        let mut templates = self.templates.write().map_err(|_| Error::Cache)?;
        Ok(Arc::clone(templates.entry(path).or_insert(parsed)))
    }
    pub fn render(&self, name: &str, model: &Model) -> Result<String> {
        let template = self.load(name)?;
        render::render(self, &template, model)
    }
    pub fn render_html(&self, name: &str, html: &str, model: &Model) -> Result<String> {
        let template = Arc::new(html::Template::parse(name, html)?);
        render::render(self, &template, model)
    }
}

pub(crate) fn text(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        value.to_java_string()
    }
}

pub(crate) fn escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            _ => output.push(ch),
        }
    }
    output
}
