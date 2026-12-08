use std::collections::VecDeque;
use std::time::SystemTime;

use serde_json::Value;
use ultrafast_webmvc::Response;
use ultrafast_webmvc::web::{HttpStatusCode, MediaType};

/// A failed assertion. Spring: `AssertionError` thrown by a `ResultMatcher`.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct MatchError(String);

impl MatchError {
    /// Spring: construct a custom matcher assertion failure.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Spring: `org.springframework.test.web.servlet.ResultMatcher`.
pub trait ResultMatcher {
    /// Spring: `ResultMatcher.match(MvcResult)`, limited to the HTTP response.
    fn check(&self, response: &Response) -> Result<(), MatchError>;
}

impl<F: Fn(&Response) -> Result<(), MatchError>> ResultMatcher for F {
    fn check(&self, response: &Response) -> Result<(), MatchError> {
        self(response)
    }
}

fn matcher(f: impl Fn(&Response) -> Result<(), MatchError>) -> impl ResultMatcher {
    f
}

fn exact<T: std::fmt::Debug + PartialEq>(
    what: &str,
    expected: T,
    actual: T,
) -> Result<(), MatchError> {
    if actual == expected {
        Ok(())
    } else {
        Err(MatchError::new(format!(
            "{what}: expected {expected:?}, got {actual:?}"
        )))
    }
}

/// Spring: `MockMvcResultMatchers.status()`.
pub fn status() -> StatusMatchers {
    StatusMatchers
}

/// Spring: `StatusResultMatchers`.
pub struct StatusMatchers;

impl StatusMatchers {
    /// Spring: `status().is(code)`, including custom HTTP codes.
    pub fn is(self, code: impl Into<HttpStatusCode>) -> impl ResultMatcher {
        let code = code.into().value();
        matcher(move |r| exact("HTTP status", code, r.status().value()))
    }

    /// Spring: `status().isOk()`.
    pub fn is_ok(self) -> impl ResultMatcher {
        self.is(200)
    }

    /// Spring: `status().isCreated()`.
    pub fn is_created(self) -> impl ResultMatcher {
        self.is(201)
    }

    /// Spring: `status().isBadRequest()`.
    pub fn is_bad_request(self) -> impl ResultMatcher {
        self.is(400)
    }

    /// Spring: `status().isNotFound()`.
    pub fn is_not_found(self) -> impl ResultMatcher {
        self.is(404)
    }

    /// Spring: `status().isInternalServerError()`.
    pub fn is_internal_server_error(self) -> impl ResultMatcher {
        self.is(500)
    }

    /// Spring: `is1xxInformational` through `is5xxServerError` (pass `1` through `5`).
    pub fn is_class(self, class: u16) -> impl ResultMatcher {
        matcher(move |r| {
            if (1..=5).contains(&class) && r.status().value() / 100 == class {
                Ok(())
            } else {
                Err(MatchError::new(format!(
                    "expected HTTP {class}xx, got {}",
                    r.status().value()
                )))
            }
        })
    }
}

/// Spring: `MockMvcResultMatchers.header()`.
pub fn header() -> HeaderMatchers {
    HeaderMatchers
}

/// Spring: `HeaderResultMatchers`.
pub struct HeaderMatchers;

impl HeaderMatchers {
    /// Spring: `header().string(name, value)`; matches the first value.
    pub fn string(self, name: impl Into<String>, value: impl Into<String>) -> impl ResultMatcher {
        let (name, value) = (name.into(), value.into());
        matcher(move |r| {
            exact(
                &format!("header {name}"),
                Some(value.as_str()),
                r.headers().get_first(&name),
            )
        })
    }

    /// Spring: `header().stringValues(name, values)`; matches the complete ordered list.
    pub fn values(self, name: &str, values: &[&str]) -> impl ResultMatcher + use<> {
        let name = name.to_owned();
        let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
        matcher(move |r| {
            exact(
                &format!("header {name}"),
                Some(values.as_slice()),
                r.headers().get(&name).map(Vec::as_slice),
            )
        })
    }

    /// Spring: `header().exists(name)`.
    pub fn exists(self, name: impl Into<String>) -> impl ResultMatcher {
        let name = name.into();
        matcher(move |r| {
            exact(
                &format!("header {name} present"),
                true,
                r.headers().contains_header(&name),
            )
        })
    }

    /// Spring: `header().doesNotExist(name)`.
    pub fn does_not_exist(self, name: impl Into<String>) -> impl ResultMatcher {
        let name = name.into();
        matcher(move |r| {
            exact(
                &format!("header {name} present"),
                false,
                r.headers().contains_header(&name),
            )
        })
    }

    /// Spring: `header().dateValue(name, value)`; compares HTTP dates at second precision.
    pub fn date(self, name: impl Into<String>, value: SystemTime) -> impl ResultMatcher {
        let name = name.into();
        matcher(move |r| {
            let actual = r
                .headers()
                .get_first(&name)
                .ok_or_else(|| MatchError::new(format!("header {name} is absent")))?;
            let actual = httpdate::parse_http_date(actual)
                .map_err(|e| MatchError::new(format!("header {name}: {e}")))?;
            let expected = value
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_err(|e| MatchError::new(format!("header {name}: {e}")))?;
            exact(
                &format!("header {name}"),
                SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(expected.as_secs()),
                actual,
            )
        })
    }
}

fn redirect_location(r: &Response) -> Option<&str> {
    match r.status().value() {
        301 | 302 | 303 | 307 | 308 => r.headers().get_first("Location"),
        _ => None,
    }
}

/// Spring: `MockMvcResultMatchers.redirectedUrl(url)`.
pub fn redirected_url(url: impl Into<String>) -> impl ResultMatcher {
    let url = url.into();
    matcher(move |r| exact("redirected URL", Some(url.as_str()), redirect_location(r)))
}

/// Spring: `redirectedUrl(null)`; assert there is no redirect response with a location.
pub fn no_redirect() -> impl ResultMatcher {
    matcher(|r| exact("redirected URL", None, redirect_location(r)))
}

/// Spring: `MockMvcResultMatchers.content()`.
pub fn content() -> ContentMatchers {
    ContentMatchers
}

/// Spring: `ContentResultMatchers`.
pub struct ContentMatchers;

/// Spring: `org.springframework.test.json.JsonCompareMode`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsonCompareMode {
    /// Spring: `STRICT`; no extra object fields, same array order.
    Strict,
    /// Spring: `LENIENT`; extra object fields allowed, same array length, any array order.
    Lenient,
}

impl ContentMatchers {
    /// Spring: `content().contentType(type)`; media types are compared after parsing.
    pub fn content_type(self, value: impl Into<String>) -> impl ResultMatcher {
        let value = value.into();
        matcher(move |r| {
            let expected = MediaType::parse_media_type(&value)
                .map_err(|e| MatchError::new(format!("expected content type: {e}")))?;
            exact(
                "Content-Type",
                Some(expected),
                r.headers().get_content_type(),
            )
        })
    }

    /// Spring: `content().string(value)`; compares UTF-8 response bodies.
    pub fn string(self, value: impl Into<String>) -> impl ResultMatcher {
        let value = value.into();
        matcher(move |r| exact("response body", value.as_str(), body_text(r)?))
    }

    /// Spring: `content().string(Matcher<String>)`, using a UTF-8 predicate.
    pub fn string_matching(
        self,
        description: impl Into<String>,
        predicate: impl Fn(&str) -> bool,
    ) -> impl ResultMatcher {
        let description = description.into();
        matcher(move |r| {
            let actual = body_text(r)?;
            if predicate(actual) {
                Ok(())
            } else {
                let excerpt = match actual.char_indices().nth(320) {
                    Some((at, _)) => format!("{:?}… ({} bytes total)", &actual[..at], actual.len()),
                    None => format!("{actual:?}"),
                };
                Err(MatchError::new(format!(
                    "response body did not match {description}: {excerpt}"
                )))
            }
        })
    }

    /// Spring: `content().string(containsString(fragment))`, using UTF-8.
    pub fn contains(self, fragment: impl Into<String>) -> impl ResultMatcher {
        let fragment = fragment.into();
        self.string_matching(format!("contains {fragment:?}"), move |s| {
            s.contains(&fragment)
        })
    }

    /// Spring: `content().bytes(value)`.
    pub fn bytes(self, value: impl Into<bytes::Bytes>) -> impl ResultMatcher {
        let value = value.into();
        matcher(move |r| exact("response bytes", &value, r.body()))
    }

    /// Spring: `content().json(expected, mode)`; accepts standard JSON.
    pub fn json(self, expected: impl Into<String>, mode: JsonCompareMode) -> impl ResultMatcher {
        let expected = expected.into();
        matcher(move |r| {
            let expected: Value = serde_json::from_str(&expected)
                .map_err(|e| MatchError::new(format!("invalid expected JSON: {e}")))?;
            let actual: Value = parse_json(r.body())?;
            if json_matches(&expected, &actual, mode) {
                Ok(())
            } else {
                Err(MatchError::new(format!(
                    "JSON ({mode:?}): expected {expected}, got {actual}"
                )))
            }
        })
    }
}

fn body_text(r: &Response) -> Result<&str, MatchError> {
    std::str::from_utf8(r.body())
        .map_err(|e| MatchError::new(format!("response body is not UTF-8: {e}")))
}

fn parse_json(body: &[u8]) -> Result<Value, MatchError> {
    serde_json::from_slice(body).map_err(|e| MatchError::new(format!("invalid response JSON: {e}")))
}

fn json_matches(expected: &Value, actual: &Value, mode: JsonCompareMode) -> bool {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            (mode == JsonCompareMode::Lenient || e.len() == a.len())
                && e.iter()
                    .all(|(k, v)| a.get(k).is_some_and(|a| json_matches(v, a, mode)))
        }
        (Value::Array(e), Value::Array(a)) if mode == JsonCompareMode::Lenient => {
            e.len() == a.len() && unordered_json(e, a, mode)
        }
        (Value::Array(e), Value::Array(a)) => {
            e.len() == a.len() && e.iter().zip(a).all(|(e, a)| json_matches(e, a, mode))
        }
        _ => expected == actual,
    }
}

fn unordered_json(expected: &[Value], actual: &[Value], mode: JsonCompareMode) -> bool {
    // A broad object in the expected array can match more than one actual object. Find a
    // one-to-one assignment by augmenting paths, rather than greedily taking the first match.
    let mut row_for_column: Vec<Option<usize>> = vec![None; actual.len()];
    let mut column_for_row = vec![None; expected.len()];
    for root in 0..expected.len() {
        let mut queue = VecDeque::from([root]);
        let mut visited = vec![None; actual.len()];
        let mut free = None;
        'search: while let Some(row) = queue.pop_front() {
            for (column, a) in actual.iter().enumerate() {
                if visited[column].is_none() && json_matches(&expected[row], a, mode) {
                    visited[column] = Some(row);
                    match row_for_column[column] {
                        None => {
                            free = Some(column);
                            break 'search;
                        }
                        Some(next) => queue.push_back(next),
                    }
                }
            }
        }
        if free.is_none() {
            return false;
        }
        while let Some(column) = free {
            let Some(row) = visited[column] else {
                return false;
            };
            row_for_column[column] = Some(row);
            free = column_for_row[row].replace(column);
        }
    }
    true
}

/// Spring: Hamcrest `equalTo`; convenience matcher value for [`json_path`].
pub fn eq(expected: impl Into<Value>) -> Value {
    expected.into()
}

/// Spring: `jsonPath(expression, equalTo(expected))`.
pub fn json_path(path: impl Into<String>, expected: impl Into<Value>) -> impl ResultMatcher {
    json_path_at(path).value(expected)
}

/// Spring: `MockMvcResultMatchers.jsonPath(expression)` for definite paths.
pub fn json_path_at(path: impl Into<String>) -> JsonPathMatchers {
    JsonPathMatchers {
        path: path.into(),
        prefix: None,
    }
}

/// Spring: `JsonPathResultMatchers`; supports `$`, `.name`, `[0]` and `["quoted key"]`.
/// Recursive descent, wildcards, filters, slices, and Java target-type coercion are not supported.
#[must_use]
pub struct JsonPathMatchers {
    path: String,
    prefix: Option<String>,
}

impl JsonPathMatchers {
    /// Spring: `JsonPathResultMatchers.prefix(...)`; require and strip a literal UTF-8 prefix.
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    /// Spring: `value(expected)`; uses `serde_json::Value` equality.
    pub fn value(self, expected: impl Into<Value>) -> impl ResultMatcher {
        let expected = expected.into();
        self.test(format!("equal to {expected}"), move |actual| {
            actual == Some(&expected)
        })
    }

    /// Spring: `value(Matcher)`, using a Rust predicate over a present JSON value.
    pub fn value_matching(
        self,
        description: impl Into<String>,
        predicate: impl Fn(&Value) -> bool,
    ) -> impl ResultMatcher {
        self.test(description, move |value| value.is_some_and(&predicate))
    }

    /// Spring: `exists()`; arrays and objects count even when empty, `null` does not.
    pub fn exists(self) -> impl ResultMatcher {
        self.test("exists and is not null", |v| {
            v.is_some_and(|v| !v.is_null())
        })
    }

    /// Spring: `doesNotExist()`; matches a missing path or `null`.
    pub fn does_not_exist(self) -> impl ResultMatcher {
        self.test("is missing or null", |v| v.is_none_or(Value::is_null))
    }

    /// Spring: `hasJsonPath()`; a JSON null is still a present path.
    pub fn has_json_path(self) -> impl ResultMatcher {
        self.test("is present", |v| v.is_some())
    }

    /// Spring: `doesNotHaveJsonPath()`; a JSON null is not missing.
    pub fn does_not_have_json_path(self) -> impl ResultMatcher {
        self.test("is missing", |v| v.is_none())
    }

    /// Spring: `isEmpty()`; matches null, empty strings, empty arrays, and empty objects.
    pub fn is_empty(self) -> impl ResultMatcher {
        self.value_matching("is empty", empty)
    }

    /// Spring: `isNotEmpty()`.
    pub fn is_not_empty(self) -> impl ResultMatcher {
        self.value_matching("is not empty", |v| !empty(v))
    }

    /// Spring: `isArray()`.
    pub fn is_array(self) -> impl ResultMatcher {
        self.value_matching("is an array", Value::is_array)
    }

    /// Spring: `isMap()`.
    pub fn is_map(self) -> impl ResultMatcher {
        self.value_matching("is an object", Value::is_object)
    }

    /// Spring: `isBoolean()`.
    pub fn is_boolean(self) -> impl ResultMatcher {
        self.value_matching("is a boolean", Value::is_boolean)
    }

    /// Spring: `isNumber()`.
    pub fn is_number(self) -> impl ResultMatcher {
        self.value_matching("is a number", Value::is_number)
    }

    /// Spring: `isString()`.
    pub fn is_string(self) -> impl ResultMatcher {
        self.value_matching("is a string", Value::is_string)
    }

    fn test(
        self,
        description: impl Into<String>,
        predicate: impl Fn(Option<&Value>) -> bool,
    ) -> impl ResultMatcher {
        let description = description.into();
        matcher(move |r| {
            let path = parse_path(&self.path)?;
            let body = match &self.prefix {
                Some(prefix) => r.body().strip_prefix(prefix.as_bytes()).ok_or_else(|| {
                    MatchError::new(format!("JSON prefix {prefix:?} was not found"))
                })?,
                None => r.body(),
            };
            let doc = parse_json(body)?;
            let actual = path.iter().try_fold(&doc, |v, item| match item {
                PathItem::Key(key) => v.get(key.as_str()),
                PathItem::Index(index) => v.get(*index),
            });
            if predicate(actual) {
                Ok(())
            } else {
                let actual = actual.map_or_else(|| "<missing>".to_owned(), Value::to_string);
                Err(MatchError::new(format!(
                    "JSON path {:?}: expected {description}, got {actual}",
                    self.path
                )))
            }
        })
    }
}

fn empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

enum PathItem {
    Key(String),
    Index(usize),
}

fn parse_path(path: &str) -> Result<Vec<PathItem>, MatchError> {
    let invalid = || MatchError::new(format!("invalid definite JSON path {path:?}"));
    let mut rest = path.strip_prefix('$').ok_or_else(invalid)?;
    let mut items = Vec::new();
    while !rest.is_empty() {
        if let Some(key) = rest.strip_prefix('.') {
            let end = key.find(['.', '[']).unwrap_or(key.len());
            if end == 0
                || !key[..end]
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
            {
                return Err(invalid());
            }
            items.push(PathItem::Key(key[..end].to_owned()));
            rest = &key[end..];
        } else if let Some(item) = rest.strip_prefix('[') {
            if item.starts_with('"') {
                let mut strings = serde_json::Deserializer::from_str(item).into_iter::<String>();
                let key = strings.next().and_then(Result::ok).ok_or_else(invalid)?;
                items.push(PathItem::Key(key));
                rest = item[strings.byte_offset()..]
                    .strip_prefix(']')
                    .ok_or_else(invalid)?;
            } else {
                let (digits, after) = item.split_once(']').ok_or_else(invalid)?;
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(invalid());
                }
                items.push(PathItem::Index(digits.parse().map_err(|_| invalid())?));
                rest = after;
            }
        } else {
            return Err(invalid());
        }
    }
    Ok(items)
}
