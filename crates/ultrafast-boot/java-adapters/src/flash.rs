//! One-use, target-matched flash attributes on the same application execution.
use std::{
    collections::HashMap,
    fmt::Write as _,
    io,
    time::{Duration, Instant},
};
use ultrafast_boot::web::mvc::{
    HandlerError, Reply, Request,
    dispatcher::request_locale,
    web::{
        HttpHeaders, MultiValueMap,
        uri::{UriComponentType, encode_uri_component},
        util::parse_query_string,
    },
};
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use super::views::{self, Attributes};

const REDIRECT: &str = "org.springframework.web.servlet.mvc.support.RedirectAttributes";
const CONCRETE: &str = "org.springframework.web.servlet.mvc.support.RedirectAttributesModelMap";
pub(super) const DESCRIPTOR: &str =
    "Lorg/springframework/web/servlet/mvc/support/RedirectAttributes;";
const SESSION: &str = "JSESSIONID";
const FLASH_LIFETIME: Duration = Duration::from_secs(180);
const SESSION_LIFETIME: Duration = Duration::from_secs(1800);

pub fn redirect_type(heap: &mut Heap) {
    views::model_type(heap);
    heap.set_parents(REDIRECT, &["org.springframework.ui.Model"]);
    heap.set_parents(CONCRETE, &["org.springframework.ui.ModelMap", REDIRECT]);
    heap.register_virtual(
        CONCRETE,
        "addFlashAttribute(java.lang.String,java.lang.Object)",
        add_flash,
    );
    heap.register_virtual(
        CONCRETE,
        "addAttribute(java.lang.String,java.lang.Object)",
        add_attribute,
    );
}

pub fn add_flash(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name, value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let key = views::string(heap, name)?;
    heap.native_mut::<Redirect>(receiver)?
        .flash
        .insert(key, value);
    Ok(receiver)
}

#[derive(Default)]
pub(super) struct Redirect {
    flash: Attributes,
    query: Vec<(String, Option<String>)>,
}

pub fn add_attribute(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name, value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let key = views::string(heap, name)?;
    let value = match heap.boxed_value(value).unwrap_or(value) {
        Value::Null => None,
        Value::Boolean(v) => Some(v.to_string()),
        Value::Byte(v) => Some(v.to_string()),
        Value::Short(v) => Some(v.to_string()),
        Value::Int(v) => Some(v.to_string()),
        Value::Long(v) => Some(v.to_string()),
        Value::Float(v) => Some(ultrafast_thymeleaf::Value::Float(v).to_java_string()),
        Value::Double(v) => Some(ultrafast_thymeleaf::Value::Double(v).to_java_string()),
        Value::Char(v) => Some(String::from_utf16_lossy(&[v])),
        Value::Ref(_) => {
            let text = if heap.string_units(value).is_some() {
                value
            } else {
                heap.invoke_virtual(value, "toString()", &[])?
            };
            (text != Value::Null)
                .then(|| views::string(heap, text))
                .transpose()?
        }
        _ => return Err(heap.throw("java.lang.VerifyError")),
    };
    let query = &mut heap.native_mut::<Redirect>(receiver)?.query;
    if let Some((_, prior)) = query.iter_mut().find(|(name, _)| *name == key) {
        *prior = value;
    } else {
        query.push((key, value));
    }
    Ok(receiver)
}

pub(super) fn new_redirect(heap: &mut Heap) -> JavaResult {
    redirect_type(heap);
    let result = heap.object(CONCRETE, &[]);
    heap.set_native_traced(result, Redirect::default(), |state, visit| {
        state.flash.values().copied().for_each(visit);
    })?;
    Ok(result)
}

pub(super) fn take(heap: &mut Heap, receiver: Value) -> JavaResult<Redirect> {
    if receiver == Value::Null {
        return Ok(Redirect::default());
    }
    Ok(std::mem::take(heap.native_mut::<Redirect>(receiver)?))
}

fn url_encode(value: &str, out: &mut String) {
    for byte in value.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'*' => {
                out.push(char::from(byte))
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
}

fn expand(
    target: &str,
    attributes: &mut Vec<(String, Option<String>)>,
    request: &Request,
) -> Result<String, HandlerError> {
    let mut output = String::new();
    let mut tail = target;
    while let Some((prefix, variable)) = tail.split_once('{') {
        let (name, rest) = variable
            .split_once('}')
            .ok_or_else(|| io::Error::other("unclosed redirect URI template variable"))?;
        if name.is_empty() || name.contains('{') || prefix.contains('}') {
            return Err(io::Error::other("invalid redirect URI template variable").into());
        }
        let value = attributes
            .iter()
            .position(|(key, _)| key == name)
            .map_or_else(
                || request.path_variable(name).map(str::to_owned),
                |index| attributes.remove(index).1,
            )
            .ok_or_else(|| io::Error::other(format!("Model has no value for key '{name}'")))?;
        output.push_str(prefix);
        output.push_str(&encode_uri_component(&value, UriComponentType::PathSegment));
        tail = rest;
    }
    output.push_str(tail);
    Ok(output)
}

struct Target {
    path: String,
    query: MultiValueMap,
    flash: Attributes,
    expires: Instant,
}

struct Session {
    expires: Instant,
    targets: Vec<Target>,
    locale: Option<Value>,
    saved_request: Option<SavedRequest>,
}

struct SavedRequest {
    method: ultrafast_boot::web::mvc::web::HttpMethod,
    host: Option<String>,
    path: String,
    query: Option<String>,
    headers: HttpHeaders,
}

pub(super) struct Sessions {
    context: String,
    sessions: HashMap<String, Session>,
}

impl Sessions {
    pub fn new(context: String) -> Self {
        Self {
            context,
            sessions: HashMap::new(),
        }
    }

    /// Enumerate only JSESSIONID attributes that can still be observed.
    pub fn roots(&mut self) -> impl Iterator<Item = Value> + '_ {
        let now = Instant::now();
        self.sessions.retain(|_, session| session.expires > now);
        for session in self.sessions.values_mut() {
            session.targets.retain(|target| target.expires > now);
        }
        self.sessions.values().flat_map(|session| {
            session.locale.into_iter().chain(
                session
                    .targets
                    .iter()
                    .flat_map(|target| target.flash.values().copied()),
            )
        })
    }

    fn session_id(request: &Request) -> Option<&str> {
        request
            .new_session()
            .map(|(id, _)| id)
            .or_else(|| request.cookie(SESSION))
            .or_else(|| request.requested_url_session())
    }

    fn cookie(&self, id: &str) -> String {
        let path = if self.context.is_empty() {
            "/"
        } else {
            &self.context
        };
        format!("{SESSION}={id}; Path={path}; HttpOnly")
    }

    pub fn locale(&self, request: &Request) -> Option<Value> {
        Self::session_id(request)
            .and_then(|id| self.sessions.get(id))
            .filter(|session| session.expires > Instant::now())
            .and_then(|session| session.locale)
    }

    pub fn update_locale(&mut self, request: &Request, locale: Option<Value>) {
        let deadline = Instant::now() + SESSION_LIFETIME;
        if let Some(session) = Self::session_id(request).and_then(|id| self.sessions.get_mut(id))
            && session.expires > Instant::now()
        {
            session.expires = deadline;
            session.locale = locale;
            return;
        }
        let Some(locale) = locale else { return };
        let id = uuid::Uuid::new_v4().simple().to_string();
        let cookie = self.cookie(&id);
        self.sessions.insert(
            id.clone(),
            Session {
                expires: deadline,
                targets: Vec::new(),
                locale: Some(locale),
                saved_request: None,
            },
        );
        request.set_new_session(id, cookie);
    }

    pub fn save_security_request(&mut self, request: &Request) -> Option<String> {
        let now = Instant::now();
        self.sessions.retain(|_, session| session.expires > now);
        let target = SavedRequest {
            method: request.method().clone(),
            host: request.header("Host").map(str::to_owned),
            path: request.path().to_owned(),
            query: request.query().map(str::to_owned),
            headers: request.headers().clone(),
        };
        let expires = now + SESSION_LIFETIME;
        if let Some(session) = Self::session_id(request).and_then(|id| self.sessions.get_mut(id)) {
            session.expires = expires;
            session.saved_request = Some(target);
            return None;
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let cookie = self.cookie(&id);
        self.sessions.insert(
            id,
            Session {
                expires,
                targets: Vec::new(),
                locale: None,
                saved_request: Some(target),
            },
        );
        Some(cookie)
    }

    pub fn continue_security_request(&mut self, request: &Request) -> Option<HttpHeaders> {
        let query = request.query()?;
        request.param("continue")?;
        let raw = query
            .split('&')
            .filter(|part| {
                !matches!(
                    part.split_once('=').map_or(*part, |(name, _)| name),
                    "continue"
                )
            })
            .collect::<Vec<_>>()
            .join("&");
        let raw = (!raw.is_empty()).then_some(raw.as_str());
        if let Some(session) = Self::session_id(request).and_then(|id| self.sessions.get_mut(id))
            && session.expires > Instant::now()
            && session.saved_request.as_ref().is_some_and(|saved| {
                saved.method == *request.method()
                    && saved.host.as_deref() == request.header("Host")
                    && saved.path == request.path()
                    && saved.query.as_deref() == raw
            })
        {
            return session.saved_request.take().map(|saved| saved.headers);
        }
        None
    }

    pub fn consume(&mut self, request: &Request) -> Attributes {
        let now = Instant::now();
        self.sessions.retain(|_, session| session.expires > now);
        let Some(session) = Self::session_id(request).and_then(|id| self.sessions.get_mut(id))
        else {
            return Attributes::new();
        };
        session.expires = now + SESSION_LIFETIME;
        if request.cookie(SESSION).is_none()
            && let Some(id) = request.requested_url_session()
        {
            request.track_url_session(id);
        }
        session.targets.retain(|target| target.expires > now);
        let params = request.query().map(parse_query_string).unwrap_or_default();
        let path = request
            .path()
            .split_once(";jsessionid=")
            .map_or(request.path(), |(path, _)| path);
        let matched = session
            .targets
            .iter()
            .enumerate()
            .filter(|(_, target)| {
                target.path == path
                    && target.query.iter().all(|(key, values)| {
                        params
                            .get(key)
                            .is_some_and(|actual| values.iter().all(|v| actual.contains(v)))
                    })
            })
            .max_by_key(|(index, target)| (target.query.iter().count(), std::cmp::Reverse(*index)))
            .map(|(index, _)| index);
        matched.map_or_else(Attributes::new, |index| session.targets.remove(index).flash)
    }

    pub fn redirect(
        &mut self,
        target: &str,
        redirect: Redirect,
        request: &Request,
    ) -> Result<Reply, HandlerError> {
        let Redirect { flash, mut query } = redirect;
        let target = expand(target, &mut query, request)?;
        if !target.starts_with('/')
            || target.starts_with("//")
            || target.contains(['\\', '{', '}'])
            || target.bytes().any(|ch| ch.is_ascii_control() || ch == b' ')
        {
            return Err(
                io::Error::other("translated redirect requires a local absolute URL").into(),
            );
        }
        let (base, fragment) = target
            .split_once('#')
            .map_or((target.as_str(), None), |(base, fragment)| {
                (base, Some(fragment))
            });
        let (path, existing_query) = base
            .split_once('?')
            .map_or((base, None), |(path, query)| (path, Some(query)));
        let mut query_text = existing_query.unwrap_or("").to_owned();
        for (key, value) in query {
            let Some(value) = value else { continue };
            if !query_text.is_empty() {
                query_text.push('&');
            }
            url_encode(&key, &mut query_text);
            query_text.push('=');
            url_encode(&value, &mut query_text);
        }
        let query =
            (!query_text.is_empty() || existing_query.is_some()).then_some(query_text.as_str());
        // The Boot servlet transport adds the context prefix to Location.
        let mut location = path.to_owned();
        let mut reply = Reply::empty().with_status(302u16).with_header(
            "Content-Language",
            request_locale(request).unwrap_or_else(|| "en".into()),
        );
        if !flash.is_empty() {
            let now = Instant::now();
            let deadline = now + SESSION_LIFETIME;
            let target = Target {
                path: path.into(),
                query: query.map(parse_query_string).unwrap_or_default(),
                flash,
                expires: now + FLASH_LIFETIME,
            };
            if let Some(session) =
                Self::session_id(request).and_then(|id| self.sessions.get_mut(id))
            {
                session.expires = deadline;
                session.targets.push(target);
            } else {
                let id = uuid::Uuid::new_v4().simple().to_string();
                reply = reply.with_header("Set-Cookie", self.cookie(&id));
                self.sessions.insert(
                    id.clone(),
                    Session {
                        expires: deadline,
                        targets: vec![target],
                        locale: None,
                        saved_request: None,
                    },
                );
                location.push_str(";jsessionid=");
                location.push_str(&id);
            }
        }
        if let Some(id) = request.url_session() {
            location.push_str(";jsessionid=");
            location.push_str(id);
        }
        if let Some(query) = query {
            location.push('?');
            location.push_str(query);
        }
        if let Some(fragment) = fragment {
            location.push('#');
            location.push_str(fragment);
        }
        Ok(reply.with_header("Location", location))
    }
}
