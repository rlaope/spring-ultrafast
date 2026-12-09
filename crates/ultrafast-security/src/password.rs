use std::{collections::HashMap, sync::Arc};

use crate::Authentication;

#[derive(Debug, thiserror::Error)]
pub enum PasswordError {
    #[error("bcrypt strength must be between 4 and 31")]
    Cost,
    #[error("bcrypt requires at most 72 UTF-8 bytes")]
    TooLong,
    #[error("bcrypt encoding failed")]
    Bcrypt,
    #[error("missing or unknown password encoder identifier")]
    UnknownEncoder,
    #[error("invalid or duplicate password encoder identifier")]
    InvalidEncoder,
}

pub trait PasswordEncoder: Send + Sync + 'static {
    fn encode(&self, raw: &str) -> Result<String, PasswordError>;
    fn matches(&self, raw: &str, encoded: &str) -> Result<bool, PasswordError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub enum BcryptVersion {
    #[default]
    A,
    B,
    Y,
}

#[derive(Debug)]
pub struct BcryptPasswordEncoder {
    cost: u32,
    version: BcryptVersion,
}

impl Default for BcryptPasswordEncoder {
    fn default() -> Self {
        Self {
            cost: 10,
            version: BcryptVersion::A,
        }
    }
}

impl BcryptPasswordEncoder {
    pub fn new(cost: u32) -> Result<Self, PasswordError> {
        if !(4..=31).contains(&cost) {
            return Err(PasswordError::Cost);
        }
        Ok(Self {
            cost,
            ..Self::default()
        })
    }

    pub fn version(mut self, version: BcryptVersion) -> Self {
        self.version = version;
        self
    }
}

impl PasswordEncoder for BcryptPasswordEncoder {
    fn encode(&self, raw: &str) -> Result<String, PasswordError> {
        if raw.len() > 72 {
            return Err(PasswordError::TooLong);
        }
        let version = match self.version {
            BcryptVersion::A => bcrypt::Version::TwoA,
            BcryptVersion::B => bcrypt::Version::TwoB,
            BcryptVersion::Y => bcrypt::Version::TwoY,
        };
        bcrypt::hash_with_result(raw, self.cost)
            .map(|hash| hash.format_for_version(version))
            .map_err(|_| PasswordError::Bcrypt)
    }

    fn matches(&self, raw: &str, encoded: &str) -> Result<bool, PasswordError> {
        if raw.len() > 72
            || !["$2a$", "$2b$", "$2y$"]
                .iter()
                .any(|prefix| encoded.starts_with(prefix))
        {
            return Ok(false);
        }
        Ok(bcrypt::verify(raw, encoded).unwrap_or(false))
    }
}

/// Explicit `{id}` registry. Never interprets an unknown format as plaintext.
pub struct DelegatingPasswordEncoder {
    encoding_id: String,
    delegates: HashMap<String, Arc<dyn PasswordEncoder>>,
}

impl DelegatingPasswordEncoder {
    pub fn new<S: Into<String>>(
        encoding_id: impl Into<String>,
        delegates: impl IntoIterator<Item = (S, Arc<dyn PasswordEncoder>)>,
    ) -> Result<Self, PasswordError> {
        let encoding_id = encoding_id.into();
        let mut by_id = HashMap::new();
        for (id, encoder) in delegates {
            let id = id.into();
            if id.is_empty() || id.contains(['{', '}']) || by_id.insert(id, encoder).is_some() {
                return Err(PasswordError::InvalidEncoder);
            }
        }
        if !by_id.contains_key(&encoding_id) {
            return Err(PasswordError::UnknownEncoder);
        }
        Ok(Self {
            encoding_id,
            delegates: by_id,
        })
    }
}

impl PasswordEncoder for DelegatingPasswordEncoder {
    fn encode(&self, raw: &str) -> Result<String, PasswordError> {
        let encoder = self
            .delegates
            .get(&self.encoding_id)
            .ok_or(PasswordError::UnknownEncoder)?;
        Ok(format!("{{{}}}{}", self.encoding_id, encoder.encode(raw)?))
    }

    fn matches(&self, raw: &str, encoded: &str) -> Result<bool, PasswordError> {
        let (id, hash) = encoded
            .strip_prefix('{')
            .and_then(|value| value.split_once('}'))
            .ok_or(PasswordError::UnknownEncoder)?;
        self.delegates
            .get(id)
            .ok_or(PasswordError::UnknownEncoder)?
            .matches(raw, hash)
    }
}

#[derive(Clone)]
pub struct UserDetails {
    principal: Authentication,
    password_hash: Arc<str>,
    enabled: bool,
}

impl UserDetails {
    pub fn new(
        username: impl Into<Arc<str>>,
        password_hash: impl Into<Arc<str>>,
        authorities: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            principal: Authentication::new(username, authorities),
            password_hash: password_hash.into(),
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AuthenticationError {
    #[error("bad credentials")]
    BadCredentials,
    #[error("user details service unavailable")]
    ServiceUnavailable,
    #[error("duplicate username")]
    DuplicateUser,
}

pub trait UserDetailsService: Send + Sync + 'static {
    fn load_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<UserDetails>, AuthenticationError>;
}

pub struct InMemoryUsers(HashMap<String, UserDetails>);

impl InMemoryUsers {
    pub fn new(users: impl IntoIterator<Item = UserDetails>) -> Result<Self, AuthenticationError> {
        let mut by_name = HashMap::new();
        for user in users {
            let name = user.principal.name().to_lowercase();
            if by_name.insert(name, user).is_some() {
                return Err(AuthenticationError::DuplicateUser);
            }
        }
        Ok(Self(by_name))
    }
}

impl UserDetailsService for InMemoryUsers {
    fn load_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<UserDetails>, AuthenticationError> {
        Ok(self.0.get(&username.to_lowercase()).cloned())
    }
}

#[derive(Clone)]
pub struct UsernamePasswordAuthentication {
    users: Arc<dyn UserDetailsService>,
    encoder: Arc<dyn PasswordEncoder>,
    missing_user_hash: Arc<str>,
}

impl UsernamePasswordAuthentication {
    pub fn new(
        users: Arc<dyn UserDetailsService>,
        encoder: Arc<dyn PasswordEncoder>,
    ) -> Result<Self, PasswordError> {
        let missing_user_hash = encoder.encode("userNotFoundPassword")?.into();
        Ok(Self {
            users,
            encoder,
            missing_user_hash,
        })
    }

    pub async fn authenticate(
        &self,
        username: &str,
        password: &str,
    ) -> Result<Authentication, AuthenticationError> {
        let provider = self.clone();
        let username = username.to_owned();
        let password = password.to_owned();
        tokio::task::spawn_blocking(move || {
            let user = provider.users.load_user_by_username(&username)?;
            let hash = user
                .as_ref()
                .map_or(provider.missing_user_hash.as_ref(), |user| {
                    &user.password_hash
                });
            let matched = provider.encoder.matches(&password, hash).unwrap_or(false);
            match user {
                Some(user) if matched && user.enabled => Ok(user.principal),
                _ => Err(AuthenticationError::BadCredentials),
            }
        })
        .await
        .map_err(|_| AuthenticationError::ServiceUnavailable)?
    }
}
