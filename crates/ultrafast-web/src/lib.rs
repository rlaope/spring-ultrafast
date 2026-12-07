//! Replaces Spring Framework's `spring-web` module.
//!
//! Shared web infrastructure used by `ultrafast-webmvc` (and later `ultrafast-webflux`):
//!
//! - [`http`]: `HttpStatus`, `HttpMethod`, `HttpHeaders`, `MediaType` (parsing, specificity,
//!   compatibility), `CacheControl`, `ResponseEntity`, `ProblemDetail` (RFC 9457).
//! - [`codec`]: `HttpMessageCodec` (Spring's `HttpMessageConverter`) with JSON (serde), text and
//!   form codecs, the codec list and content negotiation. New formats plug in here.
//! - [`pattern`] / [`path`]: `PathPattern`, `PathPatternParser`, `PathContainer` (Spring's
//!   `org.springframework.web.util.pattern`, ported element by element).
//! - [`uri`]: `UriComponentsBuilder` / `UriComponents`.
//! - [`cors`]: the `CorsConfiguration` type.
//! - [`client`]: `RestClient` (fluent, async, over `reqwest`).

pub mod client;
pub mod codec;
pub mod cors;
pub mod http;
pub mod path;
pub mod pattern;
pub mod uri;
pub mod util;

pub use client::{RestClient, RestClientError};
pub use codec::{
    BodyKind, CodecError, FormCodec, HttpMessageCodec, HttpMessageCodecs, JsonCodec, Negotiated,
    StringCodec, negotiate,
};
pub use cors::CorsConfiguration;
pub use http::{
    BodyBuilder, CacheControl, HttpHeaders, HttpMethod, HttpStatus, HttpStatusCode,
    InvalidMediaTypeException, MediaType, ProblemDetail, ResponseEntity, Series,
};
pub use path::{PathContainer, PathElement, PathOptions};
pub use pattern::{
    PathMatchInfo, PathPattern, PathPatternParser, PathRemainingMatchInfo, PatternMessage,
    PatternParseException,
};
pub use uri::{UriComponents, UriComponentsBuilder};
pub use util::MultiValueMap;

#[doc(hidden)]
pub mod __private {
    pub use erased_serde;
    pub use serde_json;
}
