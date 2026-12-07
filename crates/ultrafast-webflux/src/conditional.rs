//! Conditional request handling. Spring: `DefaultServerWebExchange#checkNotModified`
//! (RFC 9110 section 13.2.2 precedence: `If-Match`, `If-Unmodified-Since`, `If-None-Match`,
//! `If-Modified-Since`).

use std::sync::atomic::Ordering;

use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatus};

use crate::etag::ETag;
use crate::exchange::{ServerWebExchange, parse_http_date};

/// Spring: `Instant.MIN` used for "no last-modified": any negative value.
pub const NO_LAST_MODIFIED: i64 = i64::MIN;

fn is_safe(m: &HttpMethod) -> bool {
    matches!(m, HttpMethod::GET | HttpMethod::HEAD)
}

impl ServerWebExchange {
    /// Spring: `ServerWebExchange#checkNotModified(eTag, lastModified)`. `last_modified` is in
    /// epoch milliseconds (negative: unknown). Returns whether the request is "not modified"
    /// (the response status is then `304` or `412` and the caller writes no body).
    pub fn check_not_modified(&self, etag: Option<&str>, last_modified: i64) -> bool {
        let status = self.response().status_code();
        let nm = self.not_modified.load(Ordering::SeqCst);
        if nm || status.is_some_and(|s| s != HttpStatus::OK) {
            return nm;
        }
        let etag = etag.filter(|e| !e.is_empty());
        if let Some(v) = self.validate_if_match(etag) {
            self.not_modified.store(v, Ordering::SeqCst);
            self.update_state_changing(etag, last_modified);
            return v;
        }
        if let Some(v) = self.validate_if_unmodified_since(last_modified) {
            self.not_modified.store(v, Ordering::SeqCst);
            self.update_state_changing(etag, last_modified);
            return v;
        }
        match self.validate_if_none_match(etag) {
            Some(v) => self.not_modified.store(v, Ordering::SeqCst),
            None => {
                if let Some(v) = self.validate_if_modified_since(last_modified) {
                    self.not_modified.store(v, Ordering::SeqCst);
                }
            }
        }
        self.update_idempotent(etag, last_modified);
        self.not_modified.load(Ordering::SeqCst)
    }

    fn request_header_values(&self, name: &str) -> Vec<String> {
        self.request()
            .headers()
            .get(name)
            .cloned()
            .unwrap_or_default()
    }

    fn validate_if_match(&self, etag: Option<&str>) -> Option<bool> {
        if is_safe(self.request().method()) {
            return None;
        }
        let values = self.request_header_values("If-Match");
        if values.is_empty() {
            return None;
        }
        Some(self.match_requested_etags(&values, etag, false))
    }

    /// Spring: `matchRequestedETags`: `true` when none of the requested tags matches.
    fn match_requested_etags(&self, values: &[String], tag: Option<&str>, weak: bool) -> bool {
        if let Some(tag) = tag {
            let etag = ETag::create(tag);
            let unsafe_method = !is_safe(self.request().method());
            for v in values {
                for requested in ETag::parse(v) {
                    if requested.is_wildcard() && unsafe_method {
                        return false;
                    }
                    if requested.compare(&etag, !weak) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn validate_if_none_match(&self, etag: Option<&str>) -> Option<bool> {
        let values = self.request_header_values("If-None-Match");
        if values.is_empty() {
            return None;
        }
        Some(!self.match_requested_etags(&values, etag, true))
    }

    fn validate_if_unmodified_since(&self, last_modified: i64) -> Option<bool> {
        if last_modified < 0 {
            return None;
        }
        let since = parse_http_date(self.request().headers().get_first("If-Unmodified-Since"));
        if since == -1 {
            return None;
        }
        Some(since < (last_modified / 1000) * 1000)
    }

    fn validate_if_modified_since(&self, last_modified: i64) -> Option<bool> {
        if last_modified < 0 {
            return None;
        }
        let since = parse_http_date(self.request().headers().get_first("If-Modified-Since"));
        if since == -1 {
            return None;
        }
        // Spring: ChronoUnit.SECONDS.between(lastModified, since) >= 0.
        Some((since - last_modified) / 1000 >= 0)
    }

    fn update_state_changing(&self, etag: Option<&str>, last_modified: i64) {
        if self.not_modified.load(Ordering::SeqCst) {
            self.response()
                .set_status_code(HttpStatus::PRECONDITION_FAILED);
        } else {
            self.add_caching_headers(etag, last_modified);
        }
    }

    fn update_idempotent(&self, etag: Option<&str>, last_modified: i64) {
        if self.not_modified.load(Ordering::SeqCst) {
            let status = if is_safe(self.request().method()) {
                HttpStatus::NOT_MODIFIED
            } else {
                HttpStatus::PRECONDITION_FAILED
            };
            self.response().set_status_code(status);
        }
        self.add_caching_headers(etag, last_modified);
    }

    fn add_caching_headers(&self, etag: Option<&str>, last_modified: i64) {
        if !is_safe(self.request().method()) {
            return;
        }
        self.response().with_headers(|h| {
            if last_modified > 0 && h.get_first(HttpHeaders::LAST_MODIFIED).is_none() {
                h.set_last_modified(last_modified as u64);
            }
            if h.get_etag().is_none() {
                if let Some(t) = etag {
                    h.set_etag(Some(t));
                }
            }
        });
    }
}
