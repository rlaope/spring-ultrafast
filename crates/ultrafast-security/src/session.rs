use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use base64::{
    Engine,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use ring::rand::{SecureRandom, SystemRandom};
use subtle::ConstantTimeEq;
use ultrafast_webmvc::{Request, Response};

use crate::Authentication;

pub(crate) const SESSION_COOKIE: &str = "JSESSIONID";
const SESSION_LIMIT: usize = 10_000;
const INACTIVITY: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Default)]
pub(crate) struct SessionData {
    pub(crate) authentication: Option<Authentication>,
    pub(crate) csrf: Option<[u8; 32]>,
    pub(crate) saved: Option<String>,
}

struct Session {
    data: SessionData,
    last_access: Instant,
}

#[derive(Default)]
pub(crate) struct Sessions(Mutex<HashMap<String, Session>>);

impl Sessions {
    pub(crate) fn load(&self, id: Option<&str>) -> Option<SessionData> {
        let id = id.filter(|id| id.len() == 43)?;
        let mut sessions = self.0.lock().ok()?;
        let session = sessions.get_mut(id)?;
        if session.last_access.elapsed() >= INACTIVITY {
            sessions.remove(id);
            return None;
        }
        session.last_access = Instant::now();
        Some(session.data.clone())
    }

    pub(crate) fn update(
        &self,
        id: Option<&str>,
        change: impl FnOnce(&mut SessionData),
    ) -> Result<Option<String>, ()> {
        let mut sessions = self.0.lock().map_err(|_| ())?;
        if let Some(session) = id.and_then(|id| sessions.get_mut(id)) {
            change(&mut session.data);
            return Ok(None);
        }
        Self::insert(&mut sessions, change).map(Some)
    }

    pub(crate) fn rotate(
        &self,
        id: Option<&str>,
        authentication: Authentication,
    ) -> Result<String, ()> {
        let mut sessions = self.0.lock().map_err(|_| ())?;
        if let Some(id) = id {
            sessions.remove(id);
        }
        Self::insert(&mut sessions, |data| {
            data.authentication = Some(authentication)
        })
    }

    fn insert(
        sessions: &mut HashMap<String, Session>,
        change: impl FnOnce(&mut SessionData),
    ) -> Result<String, ()> {
        if sessions.len() >= SESSION_LIMIT {
            sessions.retain(|_, entry| entry.last_access.elapsed() < INACTIVITY);
        }
        if sessions.len() >= SESSION_LIMIT {
            return Err(());
        }
        let id = URL_SAFE_NO_PAD.encode(random::<32>()?);
        if sessions.contains_key(&id) {
            return Err(());
        }
        let mut data = SessionData::default();
        change(&mut data);
        sessions.insert(
            id.clone(),
            Session {
                data,
                last_access: Instant::now(),
            },
        );
        Ok(id)
    }
}

pub(crate) fn session_cookie(response: &mut Response, id: &str, secure: bool, path: &str) {
    let secure = if secure { "; Secure" } else { "" };
    response.headers_mut().add(
        "Set-Cookie",
        format!("{SESSION_COOKIE}={id}; Path={path}; HttpOnly{secure}"),
    );
}

fn random<const N: usize>() -> Result<[u8; N], ()> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| ())?;
    Ok(bytes)
}

/// Deferred token exposed to controllers and form/HTML rendering. `value` returns a fresh
/// mask per request; the secret beneath it remains tied to the server-side session.
#[derive(Clone)]
pub struct CsrfToken {
    raw: Arc<OnceLock<[u8; 32]>>,
    masked: Arc<OnceLock<String>>,
}

impl CsrfToken {
    const ATTRIBUTE: &str = "org.springframework.security.web.csrf.CsrfToken";
    pub const HEADER_NAME: &str = "X-CSRF-TOKEN";
    pub const PARAMETER_NAME: &str = "_csrf";

    pub(crate) fn new(existing: Option<[u8; 32]>) -> Self {
        let raw = existing.map_or_else(OnceLock::new, OnceLock::from);
        Self {
            raw: Arc::new(raw),
            masked: Arc::new(OnceLock::new()),
        }
    }

    pub fn from_request(request: &Request) -> Option<&Self> {
        request.attribute(Self::ATTRIBUTE)
    }
    pub(crate) fn attach(&self, request: &mut Request) {
        request.set_attribute(Self::ATTRIBUTE, self.clone());
    }
    pub(crate) fn stored(&self) -> Option<[u8; 32]> {
        self.raw.get().copied()
    }

    pub(crate) fn get_or_generate(&self) -> Result<&[u8; 32], CsrfError> {
        if self.raw.get().is_none() {
            let _ = self.raw.set(random().map_err(|_| CsrfError)?);
        }
        self.raw.get().ok_or(CsrfError)
    }

    pub fn value(&self) -> Result<&str, CsrfError> {
        if self.masked.get().is_none() {
            let raw = self.get_or_generate()?;
            let mask = random::<32>().map_err(|_| CsrfError)?;
            let mut combined = [0; 64];
            combined[..32].copy_from_slice(&mask);
            for i in 0..32 {
                combined[32 + i] = raw[i] ^ mask[i];
            }
            let _ = self.masked.set(URL_SAFE.encode(combined));
        }
        self.masked.get().map(String::as_str).ok_or(CsrfError)
    }

    pub(crate) fn verifies(&self, supplied: Option<&str>) -> Result<bool, CsrfError> {
        let raw = self.get_or_generate()?;
        let Some(value) = supplied.filter(|candidate| candidate.len() == 88) else {
            return Ok(false);
        };
        let Ok(decoded) = URL_SAFE.decode(value) else {
            return Ok(false);
        };
        if decoded.len() != 64 {
            return Ok(false);
        }
        let mut unmasked = [0; 32];
        for i in 0..32 {
            unmasked[i] = decoded[i] ^ decoded[32 + i];
        }
        Ok(bool::from(raw.ct_eq(&unmasked)))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("secure token generation failed")]
pub struct CsrfError;
