//! Translated WebMvcConfigurer registration and the session locale interceptor.
//!
//! The servlet owner supplies the current session attribute and consumes mutations;
//! Java references never enter the transport. This is the built-in interceptor
//! path; arbitrary translated servlet interceptors are not mounted here.

use ultrafast_jdk::locale;
use ultrafast_translate::runtime::{
    AppMetadata, ClassMetadata, Heap, JavaResult, MemberId, Origin, Value,
};

use crate::format::located;

pub const CONFIGURER: &str = "org.springframework.web.servlet.config.annotation.WebMvcConfigurer";
pub const LOCALE_RESOLVER: &str = "org.springframework.web.servlet.LocaleResolver";
const REGISTRY: &str = "org.springframework.web.servlet.config.annotation.InterceptorRegistry";
const REGISTRATION: &str =
    "org.springframework.web.servlet.config.annotation.InterceptorRegistration";
const INTERCEPTOR: &str = "org.springframework.web.servlet.HandlerInterceptor";
const CHANGE: &str = "org.springframework.web.servlet.i18n.LocaleChangeInterceptor";
const SESSION: &str = "org.springframework.web.servlet.i18n.SessionLocaleResolver";
const CONTEXT: &str = "org.springframework.web.servlet.LocaleContextResolver";
const ABSTRACT: &str = "org.springframework.web.servlet.i18n.AbstractLocaleResolver";
const ABSTRACT_CONTEXT: &str = "org.springframework.web.servlet.i18n.AbstractLocaleContextResolver";
const ADD_INTERCEPTORS: &str =
    "(Lorg/springframework/web/servlet/config/annotation/InterceptorRegistry;)V";

pub fn configurer_type(heap: &mut Heap) {
    heap.set_parents(CONFIGURER, &[]);
}
pub fn registry_type(heap: &mut Heap) {
    heap.set_parents(REGISTRY, &["java.lang.Object"]);
    heap.set_parents(REGISTRATION, &["java.lang.Object"]);
}
pub fn interceptor_type(heap: &mut Heap) {
    heap.set_parents(INTERCEPTOR, &[]);
}
pub fn locale_resolver_type(heap: &mut Heap) {
    heap.set_parents(LOCALE_RESOLVER, &[]);
}
pub fn session_resolver_type(heap: &mut Heap) {
    locale_resolver_type(heap);
    heap.set_parents(CONTEXT, &[LOCALE_RESOLVER]);
    heap.set_parents(ABSTRACT, &["java.lang.Object", LOCALE_RESOLVER]);
    heap.set_parents(ABSTRACT_CONTEXT, &[ABSTRACT, CONTEXT]);
    heap.set_parents(SESSION, &[ABSTRACT_CONTEXT]);
}
pub fn locale_change_type(heap: &mut Heap) {
    interceptor_type(heap);
    heap.set_parents(CHANGE, &["java.lang.Object", INTERCEPTOR]);
}

struct Resolver {
    default: Value,
}

pub fn new_session_resolver(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.set_native_traced(
        receiver,
        Resolver {
            default: Value::Null,
        },
        |state, visit| visit(state.default),
    )?;
    Ok(Value::Void)
}

pub fn set_default_locale(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [locale] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<Resolver>(receiver)?.default = locale;
    Ok(Value::Void)
}

struct Change {
    parameter: Option<String>,
}

pub fn new_locale_change(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    // The interceptor keeps only an owned query parameter name.
    heap.set_native_leaf(
        receiver,
        Change {
            parameter: Some("locale".into()),
        },
    )?;
    Ok(Value::Void)
}

pub fn set_param_name(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let parameter = match *args {
        [Value::Null] => None,
        [value] => Some(string(heap, value)?),
        _ => return Err(heap.throw("java.lang.VerifyError")),
    };
    heap.native_mut::<Change>(receiver)?.parameter = parameter;
    Ok(Value::Void)
}

pub fn add_interceptor(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [interceptor] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if interceptor == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "Interceptor is required",
        ));
    }
    heap.native_mut::<Vec<Value>>(receiver)?.push(interceptor);
    Ok(heap.object(REGISTRATION, &[]))
}

/// The servlet owner calls this for translated beans in Spring configurer order.
/// An inherited callback or another override is not implicitly enabled by this mapping.
pub fn configurer_callback(class: &ClassMetadata) -> Result<Option<MemberId<'static>>, String> {
    if !class.interfaces.contains(&CONFIGURER) {
        return Ok(None);
    }
    let mut callback = None;
    for method in class
        .methods
        .iter()
        .filter(|method| method.modifiers & 0x0009 == 0x0001)
    {
        match method.id.name {
            "addInterceptors" if method.id.descriptor == ADD_INTERCEPTORS => {
                callback = Some(method.id)
            }
            "configurePathMatch"
            | "configureContentNegotiation"
            | "configureAsyncSupport"
            | "configureDefaultServletHandling"
            | "addFormatters"
            | "addResourceHandlers"
            | "addCorsMappings"
            | "addViewControllers"
            | "configureViewResolvers"
            | "addArgumentResolvers"
            | "addReturnValueHandlers"
            | "configureMessageConverters"
            | "extendMessageConverters"
            | "configureHandlerExceptionResolvers"
            | "extendHandlerExceptionResolvers"
            | "getValidator"
            | "getMessageCodesResolver"
            | "configureApiVersioning" => {
                return Err(located(
                    method.origin,
                    CONFIGURER,
                    "callback is not implemented by the translated servlet adapter",
                ));
            }
            _ => {}
        }
    }
    Ok(callback)
}

/// Standalone adapters are allowed; a Boot app needs the translated servlet mount.
pub fn require_mount(metadata: &AppMetadata) -> Result<(), String> {
    let Some(call) = metadata.boot_calls.first() else {
        return Ok(());
    };
    if metadata
        .classpath
        .iter()
        .any(|class| class.binary_name == "jakarta.servlet.Servlet")
    {
        return Ok(()); // Boot's preflight checks the selected beans and callback shapes.
    }
    let mut origin = Origin::Source {
        file: call.file,
        line: call.line,
    };
    for class in metadata
        .classes
        .iter()
        .filter(|class| matches!(class.origin, Origin::Source { .. }))
    {
        if class.interfaces.contains(&CONFIGURER) {
            configurer_callback(class)?;
            origin = class.origin;
        }
    }
    Err(located(
        origin,
        CONFIGURER,
        "translated servlet locale/interceptors without MVC mount",
    ))
}

#[derive(Default)]
pub struct LocaleInterceptors {
    resolver: Option<Value>,
    interceptors: Vec<Value>,
}

impl LocaleInterceptors {
    pub fn roots(&self) -> impl Iterator<Item = Value> + '_ {
        self.resolver
            .into_iter()
            .chain(self.interceptors.iter().copied())
    }

    /// `resolver` is the named `localeResolver` bean, not a new independent instance.
    /// `configurers` pairs each existing bean with its metadata-validated callback.
    pub fn configure(
        heap: &mut Heap,
        resolver: Option<Value>,
        configurers: &[(Value, MemberId<'_>)],
    ) -> JavaResult<Self> {
        if let Some(resolver) = resolver {
            heap.native_mut::<Resolver>(resolver)?;
        }
        let registry = heap.object(REGISTRY, &[]);
        heap.set_native_traced(registry, Vec::<Value>::new(), |values, visit| {
            values.iter().copied().for_each(visit);
        })?;
        for &(bean, callback) in configurers {
            heap.app_invoke(callback, Some(bean), &[registry])?;
        }
        let interceptors = std::mem::take(heap.native_mut::<Vec<Value>>(registry)?);
        for &interceptor in &interceptors {
            if heap.class(interceptor) != Some(CHANGE) {
                return Err(heap.throw_with_message(
                    "java.lang.UnsupportedOperationException",
                    "translated HandlerInterceptor implementation is not supported",
                ));
            }
        }
        Ok(Self {
            resolver,
            interceptors,
        })
    }

    /// Run after handler mapping (not on an unmatched request), before form binding.
    /// `session` is the current resolver attribute; `None` when missing. Write it
    /// back only if `changed`, including on later controller/response errors.
    pub fn before_handler<'req>(
        &self,
        heap: &mut Heap,
        session: &mut Option<Value>,
        preferred: Option<&str>,
        parameter: impl Fn(&str) -> Option<&'req str>,
    ) -> JavaResult<RequestLocale> {
        let mut changed = false;
        for &interceptor in &self.interceptors {
            let name = heap.native_mut::<Change>(interceptor)?.parameter.clone();
            let Some(input) = name.as_deref().and_then(&parameter) else {
                continue;
            };
            if self.resolver.is_none() {
                return Err(heap.throw_with_message("java.lang.UnsupportedOperationException", "Cannot change HTTP Accept-Language header - use a different locale resolution strategy"));
            }
            *session = parse_locale(heap, input)?;
            changed = true;
        }
        let default = match self.resolver {
            Some(resolver) => heap.native_mut::<Resolver>(resolver)?.default,
            None => Value::Null,
        };
        let value = if let Some(locale) = *session {
            locale
        } else if default != Value::Null {
            default
        } else if let Some(preferred) = preferred {
            parse_locale(heap, preferred)?.unwrap_or(locale::get_default(heap, &[])?)
        } else {
            locale::get_default(heap, &[])?
        };
        let text = locale::text(heap, value, &[])?;
        let text = string(heap, text)?;
        let tag = if text.is_empty() {
            "und".into()
        } else if text.starts_with('_') {
            format!("und{text}").replace('_', "-")
        } else {
            text.replace('_', "-")
        };
        Ok(RequestLocale {
            value,
            tag,
            changed,
        })
    }
}

pub struct RequestLocale {
    pub value: Value,
    pub tag: String,
    pub changed: bool,
}

fn string(heap: &mut Heap, value: Value) -> JavaResult<String> {
    heap.string_units(value)
        .and_then(|units| String::from_utf16(units).ok())
        .ok_or_else(|| heap.throw("java.lang.IllegalArgumentException"))
}

fn validate(heap: &mut Heap, part: &str) -> JavaResult<()> {
    if part
        .chars()
        .all(|c| matches!(c, ' ' | '_' | '-' | '#') || c.len_utf16() == 1 && c.is_alphanumeric())
    {
        Ok(())
    } else {
        Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            &format!("Locale part \"{part}\" contains invalid characters"),
        ))
    }
}

fn parse_locale(heap: &mut Heap, input: &str) -> JavaResult<Option<Value>> {
    if input.is_empty() {
        return Ok(None);
    }
    let (language, country) = if input.contains(['_', ' ']) {
        let delim = if input.contains('_') { '_' } else { ' ' };
        let mut parts = input.splitn(3, delim);
        let language = parts.next().unwrap_or_default();
        let country = parts.next().unwrap_or_default();
        validate(heap, language)?;
        validate(heap, country)?;
        if let Some(variant) = parts.next().filter(|variant| !variant.is_empty()) {
            validate(heap, variant)?;
            return Err(heap.throw_with_message(
                "java.lang.UnsupportedOperationException",
                "translated locale variants are not supported",
            ));
        }
        (language, country)
    } else {
        validate(heap, input)?;
        let mut parts = input.split('-');
        let language = parts.next().unwrap_or_default();
        let is_alpha = |part: &str| part.bytes().all(|c| c.is_ascii_alphabetic());
        let is_region = |part: &str| {
            (part.len() == 2 && is_alpha(part))
                || (part.len() == 3 && part.bytes().all(|c| c.is_ascii_digit()))
        };
        if (2..=8).contains(&language.len())
            && is_alpha(language)
            && !language.eq_ignore_ascii_case("und")
        {
            match (parts.next(), parts.next()) {
                (None, None) => (language, ""),
                (Some(region), None) if is_region(region) => (language, region),
                _ => {
                    return Err(heap.throw_with_message(
                        "java.lang.UnsupportedOperationException",
                        "translated locale tags support only language and region",
                    ));
                }
            }
        } else {
            (input, "")
        }
    };
    locale::locale_type(heap);
    let value = heap.object("java.util.Locale", &[]);
    let language = heap.string(language.encode_utf16().collect());
    let country = heap.string(country.encode_utf16().collect());
    locale::initialize(heap, value, &[language, country])?;
    Ok(Some(value))
}
