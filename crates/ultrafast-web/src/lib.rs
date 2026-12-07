//! Replaces Spring Framework's `spring-web` module.
//!
//! Shared web infrastructure: HTTP abstractions, message converters (JSON via serde),
//! `RestClient`/`WebClient`-style clients, CORS, and the request/response model used by
//! both `ultrafast-webmvc` and `ultrafast-webflux`, on `hyper` 1.x.
