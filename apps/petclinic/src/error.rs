//! Error handling. Spring Boot: `BasicErrorController` (`/error`), which renders the `error`
//! template for browsers (`Accept: text/html`) and a JSON body otherwise
//! (`{"timestamp", "status", "error", "path"}`), plus Tomcat closing the connection after the
//! status codes it treats as fatal (400, 500, ...).
//!
//! Here a `#[controller_advice]` bean handles the framework's MVC errors and the application's
//! own [`PetclinicError`] the same way.

use serde_json::{Map, Value, json};
use ultrafast::jdbc::DataAccessError;
use ultrafast_webmvc::web::{HttpHeaders, HttpStatus, MediaType};
use ultrafast_webmvc::{
    HandlerError, ModelAndView, MvcError, Reply, ReplyBody, Request, controller_advice,
};

use crate::web::{MODEL_LOCALE, MODEL_URL_SUFFIX};

/// Errors raised by the PetClinic's controllers. Spring: the exceptions the Java controllers
/// throw (`IllegalArgumentException`, `RuntimeException`) and the `DataAccessException`s of the
/// repositories. All of them end up as a 500 error page.
#[derive(Debug, thiserror::Error)]
pub enum PetclinicError {
    /// Spring: `java.lang.IllegalArgumentException` (unknown owner or pet id).
    #[error("{0}")]
    IllegalArgument(String),
    /// Spring: `java.lang.RuntimeException` (`CrashController`).
    #[error("{0}")]
    Runtime(String),
    /// Spring: `org.springframework.dao.DataAccessException`.
    #[error(transparent)]
    DataAccess(#[from] DataAccessError),
}

/// Tomcat's `StandardHostValve`/`Http11Processor#statusDropsConnection`: the connection is
/// closed after these statuses.
fn drops_connection(status: u16) -> bool {
    matches!(status, 400 | 408 | 411 | 413 | 414 | 500 | 501 | 503)
}

/// Spring Boot's `BasicErrorController#errorHtml` is chosen when the client accepts
/// `text/html` explicitly (a browser), `#error` (JSON) otherwise.
fn accepts_html(req: &Request) -> bool {
    let Some(accept) = req.header(HttpHeaders::ACCEPT) else {
        return false;
    };
    MediaType::parse_media_types(accept)
        .map(|types| {
            types.iter().any(|t| {
                t.get_type().eq_ignore_ascii_case("text")
                    && t.get_subtype().eq_ignore_ascii_case("html")
                    && t.get_quality_value() > 0.0
            })
        })
        .unwrap_or(false)
}

/// The status of an error and the extra headers its response carries.
fn status_of(err: &HandlerError) -> (HttpStatus, HttpHeaders) {
    let mut headers = HttpHeaders::new();
    if let Some(e) = ultrafast_webmvc::error::find_cause::<MvcError>(err) {
        if let MvcError::MethodNotSupported { supported, .. } = e {
            if !supported.is_empty() {
                // Tomcat writes `Allow` with ", " between the methods.
                let methods: Vec<String> = supported.iter().map(|m| m.name().to_string()).collect();
                headers.set(HttpHeaders::ALLOW, methods.join(", "));
            }
        }
        return (e.status(), headers);
    }
    (HttpStatus::INTERNAL_SERVER_ERROR, headers)
}

/// Builds Spring Boot's error response for `err`.
pub fn error_reply(err: &HandlerError, req: &Request) -> Reply {
    let (status, mut headers) = status_of(err);
    let code = status.value();
    if drops_connection(code) {
        headers.set("Connection", "close");
    }
    if accepts_html(req) {
        // Spring Boot: `ErrorMvcAutoConfiguration` renders the `error` view with the
        // `DefaultErrorAttributes` (no message: `server.error.include-message=never`).
        let mut model = Map::new();
        model.insert("status".into(), json!(code));
        model.insert("error".into(), json!(status.reason_phrase()));
        model.insert("message".into(), json!(""));
        model.insert("path".into(), json!(req.path()));
        model.insert(MODEL_LOCALE.into(), json!("en"));
        model.insert(MODEL_URL_SUFFIX.into(), json!(""));
        let mut mav = ModelAndView::new("error");
        mav.model = model;
        mav.status = Some(status.into());
        headers.set("Content-Language", "en");
        return Reply {
            status: Some(status.into()),
            headers,
            body: ReplyBody::View(mav),
        };
    }
    let body: Value = json!({
        "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "status": code,
        "error": status.reason_phrase(),
        "path": req.path(),
    });
    Reply {
        status: Some(status.into()),
        headers,
        body: ReplyBody::Bytes {
            bytes: serde_json::to_vec(&body).unwrap_or_default().into(),
            content_type: Some(MediaType::application_json()),
        },
    }
}

/// Spring Boot: `BasicErrorController`, as a global exception handler.
#[controller_advice]
pub struct ErrorController;

#[controller_advice]
impl ErrorController {
    /// Every MVC error, application error and view rendering error.
    #[exception_handler(MvcError, PetclinicError, crate::view::TemplateError)]
    fn handle(&self, err: &HandlerError, req: &Request) -> Reply {
        error_reply(err, req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ultrafast_webmvc::web::HttpMethod;

    fn req(accept: Option<&str>) -> Request {
        let mut h = HttpHeaders::new();
        if let Some(a) = accept {
            h.add("Accept", a);
        }
        Request::new(HttpMethod::GET, "/oups", h, bytes::Bytes::new())
    }

    #[test]
    fn json_error_for_api_clients() {
        let err: HandlerError = Box::new(PetclinicError::Runtime("boom".into()));
        let reply = error_reply(&err, &req(Some("*/*")));
        assert_eq!(reply.status.map(|s| s.value()), Some(500));
        assert_eq!(reply.headers.get_first("Connection"), Some("close"));
        let ReplyBody::Bytes { bytes, .. } = reply.body else {
            panic!("json body expected");
        };
        let v: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(v["error"], "Internal Server Error");
        assert_eq!(v["path"], "/oups");
    }

    #[test]
    fn html_error_page_for_browsers() {
        let err: HandlerError = Box::new(MvcError::NoResourceFound {
            method: HttpMethod::GET,
            uri: "/nope".into(),
            path: "nope".into(),
        });
        let reply = error_reply(&err, &req(Some("text/html,*/*;q=0.8")));
        assert_eq!(reply.status.map(|s| s.value()), Some(404));
        assert!(reply.headers.get_first("Connection").is_none());
        assert!(matches!(reply.body, ReplyBody::View(ref m) if m.view_name == "error"));
    }
}
