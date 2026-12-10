//! Boot's JSON request converter and the typed MVC error boundary.
use ultrafast_boot::{
    messages::MessageSource,
    web::mvc::{HandlerError, MvcError, Request, dispatcher::request_locale, web::MediaType},
};
use ultrafast_mvc_host::body::{BodyError, RequestBody};
use ultrafast_translate::runtime::{
    AnnotationSite, AppMetadata, Heap, JavaResult, ParameterMetadata, Thrown, Value,
};

use super::{
    servlet::{UsedSites, at},
    validation,
};

const STRING: &str = "Ljava/lang/String;";
const UNREADABLE: &str = "org.springframework.http.converter.HttpMessageNotReadableException";
const UNSUPPORTED: &str = "org.springframework.web.HttpMediaTypeNotSupportedException";
const INVALID: &str = "org.springframework.web.bind.MethodArgumentNotValidException";
const BIND_EXCEPTION: &str = "org.springframework.validation.BindException";
const FIELD_ERROR: &str = "org.springframework.validation.FieldError";
const OBJECT_ERROR: &str = "org.springframework.validation.ObjectError";
const RESOLVABLE: &str = "org.springframework.context.support.DefaultMessageSourceResolvable";

struct Failure {
    error: MvcError,
    fields: Vec<validation::Violation>,
}

pub fn invalid_type(heap: &mut Heap) {
    heap.set_parents(BIND_EXCEPTION, &["java.lang.Exception"]);
    heap.set_parents(INVALID, &[BIND_EXCEPTION]);
}

pub fn field_error_type(heap: &mut Heap) {
    heap.set_parents(RESOLVABLE, &["java.lang.Object"]);
    heap.set_parents(OBJECT_ERROR, &[RESOLVABLE]);
    heap.set_parents(FIELD_ERROR, &[OBJECT_ERROR]);
}

pub fn field_error(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let field = heap
        .native_mut::<Failure>(receiver)?
        .fields
        .first()
        .cloned();
    let Some(field) = field else {
        return Ok(Value::Null);
    };
    field_error_type(heap);
    let value = heap.object(FIELD_ERROR, &[]);
    // A violation stores owned error text, not the rejected Java value.
    heap.set_native_leaf(value, field)?;
    Ok(value)
}

pub fn field_name(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let units = heap
        .native_mut::<validation::Violation>(receiver)?
        .path
        .encode_utf16()
        .collect();
    Ok(heap.string(units))
}

pub fn field_message(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let units = heap
        .native_mut::<validation::Violation>(receiver)?
        .message
        .encode_utf16()
        .collect();
    Ok(heap.string(units))
}

pub(super) struct Body {
    argument: RequestBody,
    json: Option<ultrafast_jackson::ReadPlan>,
}

impl Body {
    pub fn plan(
        metadata: &AppMetadata,
        parameter: &ParameterMetadata,
        used: &mut UsedSites,
    ) -> Result<Option<Self>, String> {
        let Some((argument, annotation)) = RequestBody::plan(parameter)? else {
            return Ok(None);
        };
        let class = argument.descriptor[1..argument.descriptor.len() - 1].replace('/', ".");
        let json = if argument.descriptor == STRING {
            None
        } else {
            if !metadata
                .classpath
                .iter()
                .any(|class| class.binary_name == ultrafast_jackson::MAPPER)
            {
                return Err(at(annotation, "translated JSON request requires Jackson 3"));
            }
            Some(
                ultrafast_jackson::ReadPlan::for_class(metadata, &class)
                    .map_err(|error| at(annotation, &error))?,
            )
        };
        allow(used, annotation);
        if argument.validate {
            let valid = super::beans::site(parameter.annotations, super::forms::VALID)
                .unwrap_or(annotation);
            validation::consume(metadata, &class, valid, used)?;
            allow(used, valid);
        }
        Ok(Some(Self { argument, json }))
    }

    pub fn resolve(
        &self,
        heap: &mut Heap,
        request: &Request,
        messages: Option<&dyn MessageSource>,
    ) -> JavaResult {
        let value = self
            .argument
            .resolve(heap, request, |heap, _, media, bytes| {
                let json = self.json.as_ref().ok_or(BodyError::Unreadable)?;
                let charset = media.get_parameter("charset").map(|s| s.trim_matches('"'));
                let input = decode(bytes, charset).ok_or(BodyError::Unreadable)?;
                json.read(heap, &input).map_err(BodyError::Java)
            });
        let value = match value {
            Ok(value) => value,
            Err(BodyError::UnsupportedMediaType) => {
                let supported = ["application/json", "application/*+json"]
                    .into_iter()
                    .filter_map(|name| MediaType::parse_media_type(name).ok())
                    .collect();
                return Err(failure(
                    heap,
                    UNSUPPORTED,
                    MvcError::MediaTypeNotSupported {
                        content_type: request
                            .content_type()
                            .ok()
                            .flatten()
                            .map(|ty| ty.to_string()),
                        supported,
                        method: request.method().clone(),
                    },
                    None,
                    Vec::new(),
                ));
            }
            Err(error) => {
                let cause = match error {
                    BodyError::Java(thrown) => Some(thrown),
                    _ => None,
                };
                return Err(failure(
                    heap,
                    UNREADABLE,
                    MvcError::NotReadable("Failed to read request".into()),
                    cause,
                    Vec::new(),
                ));
            }
        };
        if self.argument.validate && value != Value::Null {
            let locale = request_locale(request).unwrap_or_else(|| "en".into());
            let lookup = |key: &str| {
                messages
                    .and_then(|source| source.message(key, &locale, &[], None).ok())
                    .or_else(|| validation::locale_message(key, &locale).map(str::to_owned))
            };
            let violations = validation::validate(heap, value, &[], &lookup)?;
            if !violations.is_empty() {
                let errors = violations
                    .iter()
                    .map(|violation| format!("{}: {}", violation.path, violation.message))
                    .collect();
                return Err(failure(
                    heap,
                    INVALID,
                    MvcError::NotValid(errors),
                    None,
                    violations,
                ));
            }
        }
        Ok(value)
    }
}

fn allow(used: &mut UsedSites, annotation: &AnnotationSite) {
    used.insert((annotation.target, annotation.name));
}

fn decode(bytes: &[u8], charset: Option<&str>) -> Option<String> {
    let utf16 = |bytes: &[u8], parse: fn([u8; 2]) -> u16| {
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let units: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(parse)
            .collect();
        String::from_utf16(&units).ok()
    };
    if let Some(body) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return utf16(body, u16::from_be_bytes);
    }
    if let Some(body) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return utf16(body, u16::from_le_bytes);
    }
    match charset.map(str::to_ascii_lowercase).as_deref() {
        Some("utf-16" | "utf-16be") => utf16(bytes, u16::from_be_bytes),
        Some("utf-16le") => utf16(bytes, u16::from_le_bytes),
        Some("iso-8859-1" | "latin1") => Some(bytes.iter().copied().map(char::from).collect()),
        None | Some("utf-8" | "utf8") => {
            std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
                .ok()
                .map(str::to_owned)
        }
        _ => None,
    }
}

fn failure(
    heap: &mut Heap,
    class: &str,
    error: MvcError,
    cause: Option<Thrown>,
    fields: Vec<validation::Violation>,
) -> Thrown {
    let parent = match class {
        UNREADABLE => "org.springframework.http.converter.HttpMessageConversionException",
        INVALID => BIND_EXCEPTION,
        _ => "org.springframework.web.HttpMediaTypeException",
    };
    heap.set_parents(
        parent,
        &[if class == UNREADABLE {
            "java.lang.RuntimeException"
        } else {
            "java.lang.Exception"
        }],
    );
    heap.set_parents(class, &[parent]);
    let error_string = error.to_string();
    let thrown = heap.throw_with_message(class, &error_string);
    if let Some(cause) = cause {
        let message = heap.string(error_string.encode_utf16().collect());
        if let Err(error) = heap.initialize_throwable(thrown.0, message, Some(cause.0)) {
            return error;
        }
    }
    // Failure keeps only error details; the throwable payload traces the Java cause.
    if let Err(error) = heap.set_native_leaf(thrown.0, Failure { error, fields }) {
        return error;
    }
    thrown
}

pub(super) fn default_error(heap: &mut Heap, thrown: Thrown) -> Option<HandlerError> {
    let class = heap.class(thrown.0)?;
    if !matches!(class, UNREADABLE | UNSUPPORTED | INVALID) {
        return None;
    }
    heap.native_mut::<Failure>(thrown.0)
        .ok()
        .map(|failure| Box::new(failure.error.clone()) as HandlerError)
}
