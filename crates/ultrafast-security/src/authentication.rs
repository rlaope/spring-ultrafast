use std::{future::Future, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authentication {
    name: Arc<str>,
    authorities: Arc<[String]>,
    jwt_claims: Option<Arc<serde_json::Map<String, serde_json::Value>>>,
}

impl Authentication {
    pub fn new(
        name: impl Into<Arc<str>>,
        authorities: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            name: name.into(),
            authorities: authorities.into_iter().map(Into::into).collect(),
            jwt_claims: None,
        }
    }

    pub(crate) fn with_jwt_claims(
        mut self,
        claims: serde_json::Map<String, serde_json::Value>,
    ) -> Self {
        self.jwt_claims = Some(Arc::new(claims));
        self
    }

    pub fn jwt_claims(&self) -> Option<&serde_json::Map<String, serde_json::Value>> {
        self.jwt_claims.as_deref()
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn authorities(&self) -> &[String] {
        &self.authorities
    }
    pub fn has_authority(&self, authority: &str) -> bool {
        self.authorities.iter().any(|granted| granted == authority)
    }
}

/// First-order Spring authorization requirements. A missing context is anonymous.
#[derive(Clone, Debug)]
pub enum Access {
    PermitAll,
    DenyAll,
    Authenticated,
    Anonymous,
    AnyAuthority(Vec<String>),
}

#[derive(Debug, thiserror::Error)]
pub enum AccessError {
    #[error(
        "{0} should not start with ROLE_ since ROLE_ is automatically prepended when using hasRole. Consider using hasAuthority instead."
    )]
    RolePrefix(String),
    #[error("at least one authority is required")]
    EmptyAuthorities,
}

impl Access {
    pub fn has_role(role: &str) -> Result<Self, AccessError> {
        Self::has_any_role([role])
    }

    pub fn has_any_role<'a>(roles: impl IntoIterator<Item = &'a str>) -> Result<Self, AccessError> {
        let mut authorities = Vec::new();
        for role in roles {
            if role.starts_with("ROLE_") {
                return Err(AccessError::RolePrefix(role.to_owned()));
            }
            authorities.push(format!("ROLE_{role}"));
        }
        Self::has_any_authority(authorities)
    }

    pub fn has_authority(authority: impl Into<String>) -> Self {
        Self::AnyAuthority(vec![authority.into()])
    }

    pub fn has_any_authority(
        authorities: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, AccessError> {
        let authorities: Vec<_> = authorities.into_iter().map(Into::into).collect();
        if authorities.is_empty() {
            return Err(AccessError::EmptyAuthorities);
        }
        Ok(Self::AnyAuthority(authorities))
    }

    pub fn allows(&self, authentication: Option<&Authentication>) -> bool {
        match self {
            Self::PermitAll => true,
            Self::DenyAll => false,
            Self::Authenticated => authentication.is_some(),
            Self::Anonymous => authentication.is_none(),
            Self::AnyAuthority(authorities) => authentication.is_some_and(|user| {
                authorities
                    .iter()
                    .any(|authority| user.has_authority(authority))
            }),
        }
    }
}

tokio::task_local! {
    static CONTEXT: Option<Authentication>;
}

/// Authentication scoped to the request future (not inherited by spawned tasks).
pub struct SecurityContextHolder;

impl SecurityContextHolder {
    pub async fn scope<F: Future>(authentication: Option<Authentication>, future: F) -> F::Output {
        CONTEXT.scope(authentication, future).await
    }

    pub fn authentication() -> Option<Authentication> {
        CONTEXT.try_with(Clone::clone).ok().flatten()
    }
}
