//! `@RequestBody` resolution before handler invocation. The host supplies JSON conversion.

use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, Heap, ParameterMetadata, Thrown, Value,
};
use ultrafast_webmvc::{
    Request,
    web::{HttpMethod, MediaType},
};

pub const ANNOTATION: &str = "org.springframework.web.bind.annotation.RequestBody";
const STRING: &str = "Ljava/lang/String;";
const VALID: &str = "jakarta.validation.Valid";

#[derive(Clone, Copy)]
pub struct RequestBody {
    pub descriptor: &'static str,
    pub validate: bool,
    required: bool,
}

#[derive(Debug)]
pub enum BodyError {
    Unreadable,
    UnsupportedMediaType,
    Java(Thrown),
}

impl RequestBody {
    pub fn plan(parameter: &ParameterMetadata) -> Result<Option<(Self, &AnnotationSite)>, String> {
        let Some(site) = parameter
            .annotations
            .iter()
            .find(|site| super::runtime(site) && site.name == ANNOTATION)
        else {
            return Ok(None);
        };
        let error = |reason| super::annotation_error(site, reason);
        let descriptor = parameter.descriptor;
        if !descriptor.starts_with('L')
            || !descriptor.ends_with(';')
            || descriptor == "Ljava/util/Optional;"
        {
            return Err(error(
                "translated @RequestBody requires a reference type other than Optional",
            ));
        }
        let mut validate = false;
        for companion in parameter
            .annotations
            .iter()
            .filter(|site| super::runtime(site))
        {
            match companion.name {
                ANNOTATION => (),
                VALID => validate = true,
                _ => {
                    return Err(error(
                        "unsupported annotation alongside translated @RequestBody",
                    ));
                }
            }
        }
        let mut required = true;
        for (name, value) in site.arguments {
            required = match (*name, value) {
                ("required", AnnotationValue::Constant("BOOLEAN", "true")) => true,
                ("required", AnnotationValue::Constant("BOOLEAN", "false")) => false,
                _ => return Err(error("unsupported translated @RequestBody option")),
            };
        }
        Ok(Some((
            Self {
                descriptor,
                validate,
                required,
            },
            site,
        )))
    }

    /// Converts on the already-borrowed request heap. Pass the returned reference
    /// to validation (if requested) and then directly into the Java handler.
    pub fn resolve(
        self,
        heap: &mut Heap,
        request: &Request,
        convert_json: impl FnOnce(
            &mut Heap,
            &'static str,
            &MediaType,
            &[u8],
        ) -> Result<Value, BodyError>,
    ) -> Result<Value, BodyError> {
        let media = request
            .content_type()
            .map_err(|_| BodyError::UnsupportedMediaType)?;
        let bytes = request.body();
        let is_json = media.as_ref().is_some_and(|media| {
            media.get_type() == "application"
                && (media.get_subtype() == "json" || media.get_subtype().ends_with("+json"))
        });
        if self.descriptor != STRING && !is_json {
            // No converter can read the target. Spring reports 415 for the body
            // methods, except for a completely absent body and Content-Type.
            if matches!(
                *request.method(),
                HttpMethod::POST | HttpMethod::PUT | HttpMethod::PATCH
            ) && (media.is_some() || !bytes.is_empty())
            {
                return Err(BodyError::UnsupportedMediaType);
            }
            return self.check_required(Value::Null);
        }
        if bytes.is_empty() {
            return self.check_required(Value::Null);
        }
        if self.descriptor == STRING {
            // Spring's String converter defaults to ISO-8859-1, but uses UTF-8 for
            // JSON unless the request names an explicit charset.
            let charset = media.as_ref().and_then(|m| m.get_parameter("charset"));
            let units = match charset
                .map(|s| s.trim_matches('"').to_ascii_lowercase())
                .as_deref()
            {
                Some("utf-8" | "utf8") => String::from_utf8_lossy(bytes).encode_utf16().collect(),
                Some("iso-8859-1" | "latin1") => bytes.iter().copied().map(u16::from).collect(),
                None if is_json => String::from_utf8_lossy(bytes).encode_utf16().collect(),
                None => bytes.iter().copied().map(u16::from).collect(),
                Some(_) => return Err(BodyError::UnsupportedMediaType),
            };
            return Ok(heap.string(units));
        }
        let media = media
            .as_ref()
            .filter(|_| is_json)
            .ok_or(BodyError::UnsupportedMediaType)?;
        let value = convert_json(heap, self.descriptor, media, bytes)?;
        self.check_required(value)
    }

    fn check_required(self, value: Value) -> Result<Value, BodyError> {
        if self.required && value == Value::Null {
            return Err(BodyError::Unreadable);
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ultrafast_webmvc::web::{HttpHeaders, HttpMethod};

    const TARGET: &str = "LExample;";

    fn json(bytes: &'static [u8]) -> Request {
        let mut headers = HttpHeaders::new();
        headers.set(HttpHeaders::CONTENT_TYPE, "application/vnd.example+json");
        Request::new(HttpMethod::PUT, "/example", headers, bytes.into())
    }

    #[test]
    fn json_hook_keeps_the_request_bytes_target_and_heap_reference() {
        let mut heap = Heap::default();
        let example = heap.object("Example", &[]);
        let request = json(br#"{"example":{"text":"\u03a9"}}"#);
        let body = RequestBody {
            descriptor: TARGET,
            required: true,
            validate: true,
        };
        let value = body.resolve(&mut heap, &request, |owner, target, media, bytes| {
            assert_eq!(owner.class(example), Some("Example"));
            assert_eq!(target, TARGET);
            assert_eq!(media.get_subtype(), "vnd.example+json");
            assert!(std::ptr::eq(bytes, request.body().as_ref()));
            Ok(example)
        });
        assert_eq!(value.unwrap(), example);
    }

    #[test]
    fn explicit_unsupported_media_on_put_is_rejected_even_with_no_bytes() {
        let mut heap = Heap::default();
        let mut headers = HttpHeaders::new();
        headers.set(HttpHeaders::CONTENT_TYPE, "text/plain");
        let request = Request::new(HttpMethod::PUT, "/example", headers, Default::default());
        let body = RequestBody {
            descriptor: TARGET,
            required: false,
            validate: false,
        };
        assert!(matches!(
            body.resolve(&mut heap, &request, |_, _, _, _| panic!("not JSON")),
            Err(BodyError::UnsupportedMediaType)
        ));
    }

    #[test]
    fn absent_or_null_required_json_cannot_reach_the_handler() {
        let mut heap = Heap::default();
        let body = RequestBody {
            descriptor: TARGET,
            required: true,
            validate: false,
        };
        assert!(matches!(
            body.resolve(&mut heap, &json(b""), |_, _, _, _| panic!("no input")),
            Err(BodyError::Unreadable)
        ));
        assert!(matches!(
            body.resolve(&mut heap, &json(b"null"), |_, _, _, _| Ok(Value::Null)),
            Err(BodyError::Unreadable)
        ));
    }
}
