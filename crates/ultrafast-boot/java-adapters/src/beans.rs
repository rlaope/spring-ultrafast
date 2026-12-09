//! Static bean selection and same-heap singleton construction.
use std::collections::{BTreeMap, BTreeSet};
use ultrafast_boot::unsupported;
use ultrafast_context::StandardEnvironment;
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, Heap, JavaResult, MethodMetadata,
    Origin, ParameterMetadata, Retention, Value,
};

const CONFIGURATION: &str = "org.springframework.context.annotation.Configuration";
const BEAN: &str = "org.springframework.context.annotation.Bean";
const VALUE: &str = "org.springframework.beans.factory.annotation.Value";
const PROPERTIES: &str = "org.springframework.boot.context.properties.ConfigurationProperties";
const ENABLE_PROPERTIES: &str =
    "org.springframework.boot.context.properties.EnableConfigurationProperties";
const COMPONENT: &str = "org.springframework.stereotype.Component";
const SERVICE: &str = "org.springframework.stereotype.Service";
const STRING: &str = "Ljava/lang/String;";
const LOCALE_RESOLVER: &str = "Lorg/springframework/web/servlet/LocaleResolver;";
const JACKSON_AUTO_CONFIG: &str =
    "org.springframework.boot.jackson.autoconfigure.JacksonAutoConfiguration";
const JACKSON_MAPPER: &str = "Ltools/jackson/databind/ObjectMapper;";
const JACKSON_BEAN: &str = "jacksonJsonMapper";

fn translated_type<'a>(metadata: &'a AppMetadata, descriptor: &str) -> Option<&'a ClassMetadata> {
    let binary_name = descriptor
        .strip_prefix('L')?
        .strip_suffix(';')?
        .replace('/', ".");
    metadata.classes.iter().find(|class| {
        class.binary_name == binary_name && matches!(class.origin, Origin::Source { .. })
    })
}

fn assignable(metadata: &AppMetadata, actual: &str, expected: &str) -> bool {
    if actual == expected {
        return true;
    }
    let Some(actual) = translated_type(metadata, actual) else {
        return false;
    };
    let mut todo = vec![actual.name];
    let mut seen = BTreeSet::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name) {
            continue;
        }
        if let Some(class) = metadata.classes.iter().find(|class| class.name == name) {
            if format!("L{};", class.binary_name.replace('.', "/")) == expected {
                return true;
            }
            todo.extend(class.superclass);
            todo.extend(class.interfaces.iter().copied());
        }
    }
    false
}

pub(crate) fn site<'a>(
    annotations: &'a [AnnotationSite],
    name: &str,
) -> Option<&'a AnnotationSite> {
    annotations
        .iter()
        .find(|a| a.retention == Retention::Runtime && a.name == name)
}

fn argument<'a>(site: &'a AnnotationSite, name: &str) -> Option<&'a AnnotationValue> {
    site.arguments
        .iter()
        .find(|(k, _)| *k == name)
        .map(|(_, value)| value)
}

fn text(value: Option<&AnnotationValue>) -> Option<&'static str> {
    match value? {
        AnnotationValue::Constant("STRING", value) => Some(value),
        _ => None,
    }
}

fn diagnostic(origin: Origin, what: &str) -> String {
    let Origin::Source { file, line } = origin else {
        return unsupported("UF0100", what, "src/main/java", 1);
    };
    unsupported("UF0100", what, file, line)
}

fn at(site: &AnnotationSite, what: &str) -> String {
    diagnostic(
        Origin::Source {
            file: site.file,
            line: site.line,
        },
        what,
    )
}

fn constructor(class: &ClassMetadata) -> Result<&'static MethodMetadata, String> {
    let mut candidates = class.methods.iter().filter(|m| m.id.name == "<init>");
    if class.enclosing.is_none()
        && class.modifiers & (0x0200 | 0x0400) == 0
        && let Some(method) = candidates.next()
        && candidates.next().is_none()
    {
        return Ok(method);
    }
    Err(diagnostic(
        class.origin,
        &format!(
            "{} requires one top-level singleton constructor",
            class.name
        ),
    ))
}

fn bean_name(class: &ClassMetadata) -> String {
    let simple = class.name.rsplit('.').next().unwrap_or(class.name);
    let mut letters = simple.chars();
    match letters.next() {
        Some(first)
            if !(first.is_uppercase()
                && letters.clone().next().is_some_and(char::is_uppercase)) =>
        {
            first.to_lowercase().chain(letters).collect()
        }
        _ => simple.into(),
    }
}

#[derive(Debug)]
enum Input {
    Bean(String),
    Placeholder(&'static str),
    Property(String),
    StringListProperty {
        canonical: String,
        bean_name: String,
    },
    HttpSecurity,
}

#[derive(Debug)]
struct Bean {
    name: String,
    ty: String,
    method: &'static MethodMetadata,
    receiver: Option<String>,
    arguments: Vec<Input>,
}

#[derive(Default)]
pub(super) struct Beans {
    definitions: BTreeMap<String, Bean>,
    repositories: BTreeMap<String, String>,
    jackson_mapper: bool,
    controllers: BTreeMap<String, &'static ClassMetadata>,
    order: Vec<String>,
    sites: BTreeSet<(&'static str, &'static str)>,
}

fn string_list_property(
    heap: &mut Heap,
    env: &StandardEnvironment,
    canonical: &str,
    bean_name: &str,
) -> JavaResult {
    let values = env
        .get_property_vec::<String>(canonical)
        .and_then(|value| {
            if value.is_none() && canonical != bean_name {
                env.get_property_vec::<String>(bean_name)
            } else {
                Ok(value)
            }
        })
        .map_err(|error| {
            heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
        })?;
    let Some(values) = values else {
        return Ok(Value::Null);
    };
    ultrafast_jdk::list::array_list_type(heap);
    let list = heap.object("java.util.ArrayList", &[]);
    ultrafast_jdk::list::initialize(heap, list, &[])?;
    for text in values {
        let value = heap.string(text.encode_utf16().collect());
        heap.invoke_virtual(list, "add(java.lang.Object)", &[value])?;
    }
    Ok(list)
}

impl Beans {
    pub fn plan(
        metadata: &AppMetadata,
        primary: &'static ClassMetadata,
        repositories: &ultrafast_data_host::repository::Plan,
    ) -> Result<Self, String> {
        let has_class = |name| {
            metadata
                .classpath
                .iter()
                .any(|class| class.binary_name == name)
        };
        let mut beans = Self {
            jackson_mapper: has_class(JACKSON_AUTO_CONFIG) && has_class(ultrafast_jackson::MAPPER),
            repositories: repositories
                .names()
                .map(|(name, ty)| (name.into(), ty))
                .collect(),
            ..Self::default()
        };
        let package = primary.name.rsplit_once('.').map(|(p, _)| p);
        let mut properties = BTreeMap::new();
        for class in metadata
            .classes
            .iter()
            .filter(|class| matches!(class.origin, Origin::Source { .. }))
        {
            let scanned_config = package.is_none_or(|prefix| {
                class
                    .name
                    .strip_prefix(prefix)
                    .is_some_and(|suffix| suffix.starts_with('.'))
            }) && site(class.annotations, CONFIGURATION).is_some();
            if class.name != primary.name && !scanned_config {
                continue;
            }
            let Some(enable) = site(class.annotations, ENABLE_PROPERTIES) else {
                continue;
            };
            let classes = match argument(enable, "value") {
                Some(AnnotationValue::Array(classes)) => *classes,
                Some(value @ AnnotationValue::Class(_)) => std::slice::from_ref(value),
                _ => {
                    return Err(at(
                        enable,
                        "@EnableConfigurationProperties requires attributed class literals",
                    ));
                }
            };
            for class in classes {
                let AnnotationValue::Class(class) = class else {
                    return Err(at(
                        enable,
                        "@EnableConfigurationProperties requires attributed class literals",
                    ));
                };
                properties.insert(*class, enable);
            }
            beans.allow(enable);
        }
        for class in metadata
            .classes
            .iter()
            .filter(|c| matches!(c.origin, Origin::Source { .. }))
        {
            if properties.remove(class.name).is_some() {
                beans.properties(class)?;
                continue;
            }
            let scanned = package.is_none_or(|p| {
                class
                    .name
                    .strip_prefix(p)
                    .is_some_and(|n| n.starts_with('.'))
            });
            if !scanned && class.name != primary.name {
                continue;
            }
            let configuration = site(class.annotations, CONFIGURATION);
            let stereotype = configuration
                .or_else(|| site(class.annotations, COMPONENT))
                .or_else(|| site(class.annotations, SERVICE))
                .or_else(|| site(class.annotations, super::servlet::REST))
                .or_else(|| site(class.annotations, super::views::CONTROLLER))
                .or_else(|| site(class.annotations, super::responses::ADVICE));
            if class.name != primary.name && stereotype.is_none() {
                continue;
            }
            let name = if let Some(site) = stereotype {
                beans.allow(site);
                match text(argument(
                    site,
                    if site.name == super::responses::ADVICE {
                        "name"
                    } else {
                        "value"
                    },
                )) {
                    Some(value) if !value.is_empty() => value.to_owned(),
                    _ => bean_name(class),
                }
            } else {
                bean_name(class)
            };
            if site(class.annotations, super::servlet::REST).is_some()
                || site(class.annotations, super::views::CONTROLLER).is_some()
                || site(class.annotations, super::responses::ADVICE).is_some()
            {
                beans.controllers.insert(name.clone(), class);
            }
            let ctor = constructor(class)?;
            let arguments = beans.arguments(ctor)?;
            beans.insert(Bean {
                name: name.clone(),
                ty: format!("L{};", class.binary_name.replace('.', "/")),
                method: ctor,
                receiver: None,
                arguments,
            })?;
            let security_configuration = class.methods.iter().any(|method| {
                method
                    .id
                    .descriptor
                    .rsplit_once(')')
                    .is_some_and(|(_, ty)| ty == super::security::CHAIN)
                    && site(method.annotations, BEAN).is_some()
            });
            for method in class.methods {
                if let Some(bean) = site(method.annotations, BEAN) {
                    let Some(cfg) = configuration else {
                        return Err(at(bean, "translated @Bean requires @Configuration"));
                    };
                    let proxied = !matches!(
                        argument(cfg, "proxyBeanMethods"),
                        Some(AnnotationValue::Constant("BOOLEAN", "false"))
                    );
                    let ty = method.id.descriptor.rsplit_once(')').map(|(_, ty)| ty);
                    let concrete = ty
                        .and_then(|ty| translated_type(metadata, ty))
                        .is_some_and(|class| class.modifiers & (0x0200 | 0x0400) == 0);
                    if proxied {
                        if !(security_configuration
                            || concrete
                            || ty == Some(ultrafast_mvc_host::pageable::CUSTOMIZER_DESCRIPTOR))
                        {
                            return Err(at(
                                bean,
                                "@Bean requires @Configuration(proxyBeanMethods = false)",
                            ));
                        }
                        // The translator separately rejects Java calls that would need method interception.
                        if class.modifiers & 0x0010 != 0
                            || method.modifiers & (0x0010 | 0x0008) == 0x0010
                        {
                            return Err(at(
                                bean,
                                "proxied @Configuration requires overridable bean methods",
                            ));
                        }
                    }
                    beans.factory(bean, method, &name, concrete)?;
                }
            }
        }
        if let Some((class, enable)) = properties.first_key_value() {
            return Err(at(
                enable,
                &format!("@ConfigurationProperties type {class} was not translated"),
            ));
        }
        beans.link(metadata)?;
        Ok(beans)
    }

    fn allow(&mut self, annotation: &AnnotationSite) {
        self.sites.insert((annotation.target, annotation.name));
    }

    pub fn handles(&self, annotation: &AnnotationSite) -> bool {
        self.sites.contains(&(annotation.target, annotation.name))
    }

    fn insert(&mut self, bean: Bean) -> Result<(), String> {
        if self.definitions.contains_key(&bean.name)
            || self.repositories.contains_key(&bean.name)
            || (self.jackson_mapper && bean.name == JACKSON_BEAN)
        {
            return Err(diagnostic(
                bean.method.origin,
                &format!("duplicate translated bean {}", bean.name),
            ));
        }
        self.definitions.insert(bean.name.clone(), bean);
        Ok(())
    }

    fn arguments(&mut self, method: &MethodMetadata) -> Result<Vec<Input>, String> {
        method
            .parameters
            .iter()
            .map(|arg| {
                let Some(annotation) = site(arg.annotations, VALUE) else {
                    return Ok(Input::Bean(arg.descriptor.into()));
                };
                let Some(value) = text(argument(annotation, "value")) else {
                    return Err(at(annotation, "@Value requires a string literal"));
                };
                if arg.descriptor != STRING
                    || !value.starts_with("${")
                    || !value.ends_with('}')
                    || value.contains("#{")
                {
                    return Err(at(
                        annotation,
                        "@Value requires a String property placeholder",
                    ));
                }
                self.allow(annotation);
                Ok(Input::Placeholder(value))
            })
            .collect()
    }

    fn factory(
        &mut self,
        site: &AnnotationSite,
        method: &'static MethodMetadata,
        owner: &str,
        concrete: bool,
    ) -> Result<(), String> {
        let invalid = site.arguments.iter().find(|(name, value)| {
            !matches!(
                (*name, value),
                ("value" | "name", AnnotationValue::Array([]))
                    | (
                        "autowireCandidate" | "defaultCandidate",
                        AnnotationValue::Constant("BOOLEAN", "true")
                    )
                    | (
                        "bootstrap",
                        AnnotationValue::Enum(
                            "org.springframework.context.annotation.Bean.Bootstrap#DEFAULT"
                        )
                    )
                    | ("initMethod", AnnotationValue::Constant("STRING", ""))
                    | (
                        "destroyMethod",
                        AnnotationValue::Constant("STRING", "(inferred)" | "")
                    )
            )
        });
        let ty = method.id.descriptor.rsplit_once(')').map(|(_, ty)| ty);
        if let Some((name, value)) = invalid {
            return Err(at(
                site,
                &format!("@Bean unsupported option {name}={value:?}"),
            ));
        }
        let locale_resolver = ty == Some(LOCALE_RESOLVER) && method.id.name == "localeResolver";
        if (!locale_resolver
            && !concrete
            && !matches!(
                ty,
                Some(
                    STRING
                        | super::jcache::CUSTOMIZER_DESCRIPTOR
                        | super::security::CHAIN
                        | super::security::CUSTOMIZER
                        | super::security::PASSWORD_ENCODER
                        | ultrafast_mvc_host::pageable::CUSTOMIZER_DESCRIPTOR
                )
            ))
            || method.modifiers & (0x0002 | 0x0400) != 0
        {
            return Err(at(
                site,
                "@Bean requires a supported accessible factory return type with default lifecycle",
            ));
        }
        self.allow(site);
        let mut arguments = self.arguments(method)?;
        if ty == Some(super::security::CHAIN) {
            let mut count = 0;
            for argument in &mut arguments {
                if matches!(argument, Input::Bean(descriptor) if descriptor == super::security::HTTP)
                {
                    *argument = Input::HttpSecurity;
                    count += 1;
                }
            }
            if count != 1 {
                return Err(at(
                    site,
                    "translated SecurityFilterChain requires one HttpSecurity factory argument",
                ));
            }
        }
        self.insert(Bean {
            name: method.id.name.into(),
            ty: ty.expect("validated bean descriptor").into(),
            method,
            receiver: (method.modifiers & 0x0008 == 0).then(|| owner.into()),
            arguments,
        })
    }

    fn properties(&mut self, class: &'static ClassMetadata) -> Result<(), String> {
        let Some(site) = site(class.annotations, PROPERTIES) else {
            return Err(diagnostic(
                class.origin,
                "registered type lacks @ConfigurationProperties",
            ));
        };
        let left = text(argument(site, "prefix")).unwrap_or("");
        let right = text(argument(site, "value")).unwrap_or("");
        let prefix = if left.is_empty() { right } else { left };
        if prefix.is_empty()
            || (!left.is_empty() && !right.is_empty() && left != right)
            || !matches!(
                argument(site, "ignoreInvalidFields"),
                Some(AnnotationValue::Constant("BOOLEAN", "false"))
            )
            || !matches!(
                argument(site, "ignoreUnknownFields"),
                Some(AnnotationValue::Constant("BOOLEAN", "true"))
            )
        {
            return Err(at(
                site,
                "@ConfigurationProperties requires a canonical prefix and default flags",
            ));
        }
        let method = constructor(class)?;
        let arguments = method
            .parameters
            .iter()
            .map(|parameter: &ParameterMetadata| {
                let name = parameter
                    .name
                    .filter(|n| n.bytes().all(|c| c.is_ascii_lowercase()));
                if let Some(name) = name
                    && parameter.descriptor == STRING && class.superclass == Some("java.lang.Record")
                {
                    Ok(Input::Property(format!("{prefix}.{name}")))
                } else if let Some(name) = parameter.name
                    && method.id.descriptor == "(Ljava/util/List;)V"
                    && method.generic_signature == Some("(Ljava/util/List<Ljava/lang/String;>;)V")
                {
                    let mut canonical = format!("{prefix}.");
                    for ch in name.chars() {
                        if ch.is_ascii_uppercase() { canonical.push('-'); }
                        canonical.push(ch.to_ascii_lowercase());
                    }
                    Ok(Input::StringListProperty { canonical, bean_name: format!("{prefix}.{name}") })
                } else {
                    Err(at(
                        site,
                        "@ConfigurationProperties requires String record components or one List<String> constructor component",
                    ))
                }
            })
            .collect::<Result<_, _>>()?;
        self.allow(site);
        self.insert(Bean {
            name: format!("{prefix}-{}", class.binary_name),
            ty: format!("L{};", class.binary_name.replace('.', "/")),
            method,
            receiver: None,
            arguments,
        })
    }

    fn link(&mut self, metadata: &AppMetadata) -> Result<(), String> {
        let mut candidates = self.repositories.clone();
        candidates.extend(
            self.definitions
                .values()
                .map(|bean| (bean.name.clone(), bean.ty.clone())),
        );
        if self.jackson_mapper {
            candidates.insert(JACKSON_BEAN.into(), JACKSON_MAPPER.into());
        }
        for bean in self.definitions.values_mut() {
            for arg in &mut bean.arguments {
                if let Input::Bean(ty) = arg {
                    let matches = candidates
                        .iter()
                        .filter(|(_, actual)| assignable(metadata, actual, ty))
                        .map(|(name, _)| name)
                        .collect::<Vec<_>>();
                    let [name] = matches.as_slice() else {
                        return Err(diagnostic(
                            bean.method.origin,
                            &format!("bean {} does not have one candidate for {ty}", bean.name),
                        ));
                    };
                    *ty = (*name).clone();
                }
            }
        }
        let mut ready = self.repositories.keys().cloned().collect::<BTreeSet<_>>();
        if self.jackson_mapper {
            ready.insert(JACKSON_BEAN.into());
        }
        while self.order.len() != self.definitions.len() {
            let mut progressed = false;
            for (name, bean) in &self.definitions {
                if !ready.contains(name)
                    && bean.receiver.as_ref().is_none_or(|n| ready.contains(n))
                    && bean
                        .arguments
                        .iter()
                        .all(|a| !matches!(a, Input::Bean(dep) if !ready.contains(dep)))
                {
                    progressed = true;
                    ready.insert(name.clone());
                    self.order.push(name.clone());
                }
            }
            if !progressed {
                let bean = self
                    .definitions
                    .values()
                    .find(|b| !ready.contains(&b.name))
                    .expect("loop requires a remaining bean");
                return Err(diagnostic(
                    bean.method.origin,
                    &format!("circular dependency for bean {}", bean.name),
                ));
            }
        }
        Ok(())
    }

    pub fn classes<'a>(
        &'a self,
        metadata: &'a AppMetadata,
    ) -> impl Iterator<Item = (&'a str, &'static ClassMetadata)> {
        self.definitions.values().filter_map(|bean| {
            if bean.receiver.is_some() || bean.method.id.name != "<init>" {
                return None;
            }
            let class = metadata
                .classes
                .iter()
                .find(|class| class.name == bean.method.id.class)?;
            Some((bean.name.as_str(), class))
        })
    }

    pub fn locale_plan(&self, metadata: &AppMetadata) -> Result<super::locale::Plan, String> {
        super::locale::Plan::new(
            metadata,
            self.classes(metadata),
            self.definitions.contains_key("localeResolver"),
        )
    }

    pub fn controllers(&self) -> impl Iterator<Item = (&str, &'static ClassMetadata)> {
        self.controllers
            .iter()
            .map(|(name, class)| (name.as_str(), *class))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.order
            .iter()
            .chain(self.repositories.keys())
            .map(String::as_str)
            .chain(self.jackson_mapper.then_some(JACKSON_BEAN))
    }

    pub fn enable_caching(
        &self,
        primary: &ClassMetadata,
        metadata: &AppMetadata,
    ) -> Result<Option<AnnotationSite>, String> {
        let mut found = None;
        for class in metadata.classes {
            let Some(enable) = site(class.annotations, super::advice::ENABLE) else {
                continue;
            };
            if !self
                .definitions
                .values()
                .any(|bean| bean.method.id.class == class.name && bean.method.id.name == "<init>")
            {
                continue;
            }
            if class.name != primary.name && site(class.annotations, CONFIGURATION).is_none() {
                return Err(at(
                    enable,
                    "translated @EnableCaching requires a configuration class",
                ));
            }
            if found.replace(*enable).is_some() {
                return Err(at(
                    enable,
                    "multiple translated @EnableCaching declarations",
                ));
            }
        }
        Ok(found)
    }

    pub fn customizer(&self) -> Result<Option<&str>, String> {
        let mut candidates = self
            .definitions
            .values()
            .filter(|bean| bean.ty == super::jcache::CUSTOMIZER_DESCRIPTOR);
        let first = candidates.next().map(|bean| bean.name.as_str());
        if let Some(other) = candidates.next() {
            return Err(diagnostic(
                other.method.origin,
                "multiple translated JCacheManagerCustomizer beans",
            ));
        }
        Ok(first)
    }

    pub fn security_factory(&self, ty: &str) -> Result<Option<&str>, String> {
        let mut matches = self.definitions.values().filter(|bean| bean.ty == ty);
        let first = matches.next();
        if let Some(other) = matches.next() {
            return Err(diagnostic(
                other.method.origin,
                &format!("multiple translated factories for {ty}"),
            ));
        }
        Ok(first.map(|bean| bean.name.as_str()))
    }

    pub fn create(
        &self,
        heap: &mut Heap,
        env: &StandardEnvironment,
        mut values: BTreeMap<String, Value>,
        advice: &super::advice::Plan,
        customizer: Option<(&str, Value)>,
    ) -> JavaResult<BTreeMap<String, Value>> {
        if self.jackson_mapper {
            values.insert(JACKSON_BEAN.into(), ultrafast_jackson::new_mapper(heap)?);
        }
        for name in &self.order {
            let bean = &self.definitions[name];
            let args = bean
                .arguments
                .iter()
                .map(|arg| {
                    match arg {
                        Input::Bean(dep) => Ok(values[dep]),
                        Input::Placeholder(value) => env
                            .resolve_placeholders(value)
                            .map(|s| heap.string(s.encode_utf16().collect())),
                        Input::Property(key) => env.get_property(key).map(|value| {
                            value.map_or(Value::Null, |s| heap.string(s.encode_utf16().collect()))
                        }),
                        Input::HttpSecurity => return ultrafast_security_host::dsl::new_http(heap),
                        Input::StringListProperty {
                            canonical,
                            bean_name,
                        } => return string_list_property(heap, env, canonical, bean_name),
                    }
                    .map_err(|err| {
                        heap.throw_with_message("java.lang.IllegalStateException", &err.to_string())
                    })
                })
                .collect::<JavaResult<Vec<_>>>()?;
            let method = bean.method.id;
            let value = if method.name == "<init>" {
                heap.app_construct(method.class, method.descriptor, &args)?
            } else {
                let recv = bean.receiver.as_ref().map(|n| values[n]);
                heap.app_invoke(method, recv, &args)?
            };
            if value == Value::Null {
                return Err(heap.throw_with_message(
                    "java.lang.IllegalStateException",
                    "translated @Bean returned null",
                ));
            }
            let value = if heap.class(value).is_some_and(|class| advice.proxies(class)) {
                heap.proxy(value)?
            } else {
                value
            };
            if let Some((customizer_name, manager)) = customizer
                && name == customizer_name
            {
                super::jcache::customize(heap, value, manager)?;
            }
            values.insert(name.clone(), value);
        }
        Ok(values)
    }
}
