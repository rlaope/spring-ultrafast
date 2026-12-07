//! HTTP message codecs. Spring: `org.springframework.http.converter.HttpMessageConverter` and
//! its implementations (`StringHttpMessageConverter`, `MappingJackson2HttpMessageConverter` /
//! `JacksonJsonHttpMessageConverter`, `FormHttpMessageConverter`).
//!
//! A codec turns bytes into a value and a value into bytes for some media types. Values are
//! passed type-erased through `erased_serde`, so one codec handles every `serde` type and new
//! codecs (XML from `ultrafast-oxm`, CBOR, ...) plug in without touching the MVC pipeline:
//! implement [`HttpMessageCodec`] and add it to [`HttpMessageCodecs`] (or register it as a bean
//! that provides `dyn HttpMessageCodec`; `ultrafast-webmvc` picks those up).

use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::http::MediaType;

/// What the body is on the Rust side; codecs say which kinds they handle. Spring decides this
/// with `canRead(Class)` / `canWrite(Class)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    /// A `String` / `&str` body (Spring: `String.class`).
    Text,
    /// Any other `serde` value (Spring: a POJO, `Map`, record, ...).
    Object,
}

/// A codec failure. Spring: `HttpMessageNotReadableException` / `HttpMessageNotWritableException`.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    /// The body could not be read (bad syntax, wrong shape, invalid UTF-8).
    /// Spring: `HttpMessageNotReadableException`.
    #[error("HttpMessageNotReadableException: {0}")]
    NotReadable(String),
    /// The value could not be written. Spring: `HttpMessageNotWritableException`.
    #[error("HttpMessageNotWritableException: {0}")]
    NotWritable(String),
}

/// Receives a type-erased deserializer from [`HttpMessageCodec::read`].
pub type DeserializeSink<'s> = dyn for<'de> FnMut(&mut dyn erased_serde::Deserializer<'de>) -> Result<(), erased_serde::Error>
    + 's;

/// Reads and writes HTTP bodies. Spring: `org.springframework.http.converter.HttpMessageConverter`.
///
/// Implement this to add a format; see the module docs for registration.
pub trait HttpMessageCodec: Send + Sync + 'static {
    /// Spring: `getSupportedMediaTypes`.
    fn supported_media_types(&self) -> Vec<MediaType>;

    /// Whether the codec reads bodies of this kind (Spring: `canRead(Class, null)`).
    fn reads(&self, kind: BodyKind) -> bool;

    /// Whether the codec writes values of this kind (Spring: `canWrite(Class, null)`).
    fn writes(&self, kind: BodyKind) -> bool;

    /// Spring: `canRead(Class, MediaType)`: some supported type includes `content_type`
    /// (a missing `Content-Type` counts as readable).
    fn can_read(&self, kind: BodyKind, content_type: Option<&MediaType>) -> bool {
        self.reads(kind)
            && content_type
                .is_none_or(|ct| self.supported_media_types().iter().any(|s| s.includes(ct)))
    }

    /// Spring: `canWrite(Class, MediaType)`: some supported type is compatible with `media`.
    fn can_write(&self, kind: BodyKind, media: Option<&MediaType>) -> bool {
        self.writes(kind)
            && media.is_none_or(|m| {
                m.is_wildcard_type()
                    || self
                        .supported_media_types()
                        .iter()
                        .any(|s| s.is_compatible_with(m))
            })
    }

    /// The `Content-Type` to send for the selected media type (Spring:
    /// `addDefaultHeaders`: the string codec adds `charset=UTF-8`).
    fn content_type_for(&self, selected: &MediaType) -> MediaType {
        selected.clone()
    }

    /// Spring: `HttpMessageConverter#write`.
    fn write(
        &self,
        value: &dyn erased_serde::Serialize,
        media: &MediaType,
    ) -> Result<Vec<u8>, CodecError>;

    /// Spring: `HttpMessageConverter#read`. Hands a deserializer over `body` to `sink`.
    fn read(
        &self,
        body: &[u8],
        content_type: Option<&MediaType>,
        sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError>;
}

/// Reads a `T` with `codec`.
pub fn read_value<T: DeserializeOwned>(
    codec: &dyn HttpMessageCodec,
    body: &[u8],
    content_type: Option<&MediaType>,
) -> Result<T, CodecError> {
    let mut out: Option<T> = None;
    codec.read(body, content_type, &mut |d| {
        out = Some(erased_serde::deserialize::<T>(d)?);
        Ok(())
    })?;
    out.ok_or_else(|| CodecError::NotReadable("codec produced no value".into()))
}

/// Writes `value` with `codec`.
pub fn write_value<T: Serialize + ?Sized>(
    codec: &dyn HttpMessageCodec,
    value: &T,
    media: &MediaType,
) -> Result<Vec<u8>, CodecError> {
    codec.write(&value as &dyn erased_serde::Serialize, media)
}

fn utf8(body: &[u8]) -> Result<&str, CodecError> {
    std::str::from_utf8(body)
        .map_err(|e| CodecError::NotReadable(format!("Invalid UTF-8 request body: {e}")))
}

/// JSON via `serde_json`. Spring: `JacksonJsonHttpMessageConverter`
/// (`application/json`, `application/*+json`).
#[derive(Clone, Copy, Debug, Default)]
pub struct JsonCodec;

impl HttpMessageCodec for JsonCodec {
    fn supported_media_types(&self) -> Vec<MediaType> {
        vec![
            MediaType::application_json(),
            MediaType::new("application", "*+json").expect("valid"),
        ]
    }
    fn reads(&self, _kind: BodyKind) -> bool {
        true
    }
    fn writes(&self, _kind: BodyKind) -> bool {
        true
    }
    fn write(
        &self,
        value: &dyn erased_serde::Serialize,
        _media: &MediaType,
    ) -> Result<Vec<u8>, CodecError> {
        serde_json::to_vec(value).map_err(|e| CodecError::NotWritable(e.to_string()))
    }
    fn read(
        &self,
        body: &[u8],
        _ct: Option<&MediaType>,
        sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError> {
        let mut de = serde_json::Deserializer::from_slice(body);
        let r = sink(&mut <dyn erased_serde::Deserializer>::erase(&mut de));
        r.map_err(|e| CodecError::NotReadable(format!("JSON parse error: {e}")))?;
        de.end()
            .map_err(|e| CodecError::NotReadable(format!("JSON parse error: {e}")))
    }
}

/// Plain text. Spring: `StringHttpMessageConverter` (`text/plain`, `*/*`, UTF-8 by default).
#[derive(Clone, Copy, Debug, Default)]
pub struct StringCodec;

impl HttpMessageCodec for StringCodec {
    fn supported_media_types(&self) -> Vec<MediaType> {
        vec![MediaType::text_plain(), MediaType::all()]
    }
    fn reads(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Text
    }
    fn writes(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Text
    }
    fn content_type_for(&self, selected: &MediaType) -> MediaType {
        // Spring: `addDefaultHeaders` adds no charset for JSON types.
        let json = MediaType::application_json();
        let plus_json = MediaType::new("application", "*+json").expect("valid");
        if selected.get_charset().is_some()
            || (selected.is_concrete()
                && (selected.is_compatible_with(&json) || selected.is_compatible_with(&plus_json)))
        {
            return selected.clone();
        }
        let mut params: Vec<(&str, &str)> = selected
            .get_parameters()
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        params.push(("charset", "UTF-8"));
        MediaType::with_params(selected.get_type(), selected.get_subtype(), &params)
            .unwrap_or_else(|_| selected.clone())
    }
    fn write(
        &self,
        value: &dyn erased_serde::Serialize,
        _media: &MediaType,
    ) -> Result<Vec<u8>, CodecError> {
        match serde_json::to_value(value).map_err(|e| CodecError::NotWritable(e.to_string()))? {
            serde_json::Value::String(s) => Ok(s.into_bytes()),
            other => Ok(other.to_string().into_bytes()),
        }
    }
    fn read(
        &self,
        body: &[u8],
        _ct: Option<&MediaType>,
        sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError> {
        let s = utf8(body)?;
        let de = serde::de::value::StrDeserializer::<erased_serde::Error>::new(s);
        let mut de = <dyn erased_serde::Deserializer>::erase(de);
        sink(&mut de).map_err(|e| CodecError::NotReadable(e.to_string()))
    }
}

/// HTML forms. Spring: `FormHttpMessageConverter` for `application/x-www-form-urlencoded`
/// (reads into any `serde` struct; field values are parsed from strings).
#[derive(Clone, Copy, Debug, Default)]
pub struct FormCodec;

impl HttpMessageCodec for FormCodec {
    fn supported_media_types(&self) -> Vec<MediaType> {
        vec![MediaType::application_form_urlencoded()]
    }
    fn reads(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Object
    }
    fn writes(&self, _kind: BodyKind) -> bool {
        false
    }
    fn write(
        &self,
        value: &dyn erased_serde::Serialize,
        _media: &MediaType,
    ) -> Result<Vec<u8>, CodecError> {
        serde_urlencoded::to_string(value)
            .map(String::into_bytes)
            .map_err(|e| CodecError::NotWritable(e.to_string()))
    }
    fn read(
        &self,
        body: &[u8],
        _ct: Option<&MediaType>,
        sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError> {
        utf8(body)?;
        let de = serde_urlencoded::Deserializer::new(form_urlencoded::parse(body));
        let mut de = <dyn erased_serde::Deserializer>::erase(de);
        sink(&mut de).map_err(|e| CodecError::NotReadable(e.to_string()))
    }
}

/// An ordered list of codecs. Spring: `HttpMessageConverters` (the converter list of
/// `RequestMappingHandlerAdapter` / `RestClient`).
#[derive(Clone)]
pub struct HttpMessageCodecs {
    codecs: Vec<Arc<dyn HttpMessageCodec>>,
}

impl Default for HttpMessageCodecs {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl std::fmt::Debug for HttpMessageCodecs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HttpMessageCodecs({} codecs)", self.codecs.len())
    }
}

impl HttpMessageCodecs {
    /// No codecs.
    pub fn empty() -> Self {
        HttpMessageCodecs { codecs: Vec::new() }
    }

    /// Spring MVC's `@RequestBody`/`@ResponseBody` defaults that apply to Rust values: string,
    /// then JSON. [`FormCodec`] is opt-in: Spring's form converter only reads `MultiValueMap`,
    /// so it never answers for an object body (and must not appear in a 415 `Accept` list).
    pub fn with_defaults() -> Self {
        HttpMessageCodecs {
            codecs: vec![Arc::new(StringCodec), Arc::new(JsonCodec)],
        }
    }

    /// Appends a codec (lowest priority).
    pub fn add(&mut self, codec: Arc<dyn HttpMessageCodec>) {
        self.codecs.push(codec);
    }

    /// Inserts a codec first (highest priority).
    pub fn add_first(&mut self, codec: Arc<dyn HttpMessageCodec>) {
        self.codecs.insert(0, codec);
    }

    /// The codecs in order.
    pub fn codecs(&self) -> &[Arc<dyn HttpMessageCodec>] {
        &self.codecs
    }

    /// The first codec that can read `kind` with `content_type`.
    pub fn reader(
        &self,
        kind: BodyKind,
        content_type: Option<&MediaType>,
    ) -> Option<&Arc<dyn HttpMessageCodec>> {
        self.codecs.iter().find(|c| c.can_read(kind, content_type))
    }

    /// Every media type some codec can read for `kind` (Spring: the `Accept` header of a 415).
    pub fn readable_media_types(&self, kind: BodyKind) -> Vec<MediaType> {
        let mut out: Vec<MediaType> = Vec::new();
        for c in self.codecs.iter().filter(|c| c.reads(kind)) {
            for m in c.supported_media_types() {
                if !out.contains(&m) {
                    out.push(m);
                }
            }
        }
        out
    }

    /// Every media type some codec can write for `kind` (Spring: `getProducibleMediaTypes`).
    pub fn producible_media_types(&self, kind: BodyKind) -> Vec<MediaType> {
        let mut out: Vec<MediaType> = Vec::new();
        for c in self.codecs.iter().filter(|c| c.writes(kind)) {
            for m in c.supported_media_types() {
                if !out.contains(&m) {
                    out.push(m);
                }
            }
        }
        out
    }

    /// The first codec that can write `kind` as `media`.
    pub fn writer(&self, kind: BodyKind, media: &MediaType) -> Option<&Arc<dyn HttpMessageCodec>> {
        self.codecs.iter().find(|c| c.can_write(kind, Some(media)))
    }

    /// Reads a `T` from `body`, choosing the codec by `content_type`.
    pub fn read<T: DeserializeOwned>(
        &self,
        kind: BodyKind,
        body: &[u8],
        content_type: Option<&MediaType>,
    ) -> Result<T, ReadError> {
        let codec = self
            .reader(kind, content_type)
            .ok_or_else(|| ReadError::UnsupportedMediaType(content_type.cloned()))?;
        read_value::<T>(codec.as_ref(), body, content_type).map_err(ReadError::Codec)
    }
}

/// Failure of [`HttpMessageCodecs::read`].
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// No codec reads this content type. Spring: `HttpMediaTypeNotSupportedException`.
    #[error("HttpMediaTypeNotSupportedException: Content-Type {0:?} is not supported")]
    UnsupportedMediaType(Option<MediaType>),
    /// The codec failed.
    #[error(transparent)]
    Codec(CodecError),
}

/// The negotiated result of [`negotiate`].
#[derive(Debug, Clone, PartialEq)]
pub enum Negotiated {
    /// Write with this media type (quality removed).
    Selected(MediaType),
    /// Nothing acceptable. Spring: `HttpMediaTypeNotAcceptableException` with the producible types.
    NotAcceptable(Vec<MediaType>),
}

/// Spring: `AbstractMessageConverterMethodProcessor#writeWithMessageConverters` media type
/// selection: compatible pairs of acceptable and producible types, most specific first, the
/// first concrete one wins (`*/*` and `application/*` fall back to `application/octet-stream`).
pub fn negotiate(acceptable: &[MediaType], producible: &[MediaType]) -> Negotiated {
    let all = [MediaType::all()];
    let acceptable = if acceptable.is_empty() {
        &all[..]
    } else {
        acceptable
    };
    let mut compatible: Vec<MediaType> = Vec::new();
    for a in acceptable {
        for p in producible {
            if a.is_compatible_with(p) {
                let m = most_specific(a, p);
                if !compatible.contains(&m) {
                    compatible.push(m);
                }
            }
        }
    }
    if compatible.is_empty() {
        return Negotiated::NotAcceptable(producible.to_vec());
    }
    MediaType::sort_by_specificity(&mut compatible);
    for m in &compatible {
        if m.is_concrete() {
            return Negotiated::Selected(m.remove_quality_value());
        }
        if m.equals_type_and_subtype(&MediaType::all())
            || (m.get_type() == "application" && m.get_subtype() == "*")
        {
            return Negotiated::Selected(MediaType::application_octet_stream());
        }
    }
    Negotiated::NotAcceptable(producible.to_vec())
}

/// Spring: `getMostSpecificMediaType` (the produce type takes the accept type's quality).
fn most_specific(accept: &MediaType, produce: &MediaType) -> MediaType {
    let q = accept.get_quality_value();
    let produce_q = if (q - 1.0).abs() > f64::EPSILON {
        let mut params: Vec<(String, String)> = produce
            .get_parameters()
            .iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case("q"))
            .cloned()
            .collect();
        params.push(("q".into(), format!("{q}")));
        let refs: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        MediaType::with_params(produce.get_type(), produce.get_subtype(), &refs)
            .unwrap_or_else(|_| produce.clone())
    } else {
        produce.clone()
    };
    if accept.is_less_specific(&produce_q) {
        produce_q
    } else {
        accept.clone()
    }
}
