use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{hmac, signature};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::Authentication;

#[derive(Debug, thiserror::Error)]
pub enum JwtError {
    #[error("HS256 requires a key of at least 256 bits")]
    WeakKey,
    #[error("malformed JWT")]
    Malformed,
    #[error("JWT algorithm does not match the configured decoder")]
    Algorithm,
    #[error("JWT signature validation failed")]
    Signature,
    #[error("Jwt expired at {0}")]
    Expired(String),
    #[error("Jwt used before {0}")]
    NotYetValid(String),
    #[error("JWT issuer is invalid")]
    Issuer,
    #[error("JWT audience is invalid")]
    Audience,
    #[error("JWT exp is required")]
    MissingExpiry,
}

/// Validation settings for a pinned decoder. Issuer and audience are enforced when configured.
#[derive(Clone)]
pub struct JwtValidators {
    skew: u32,
    issuer: Option<String>,
    audience: Option<String>,
    require_expiry: bool,
}

impl Default for JwtValidators {
    fn default() -> Self {
        Self {
            skew: 60,
            issuer: None,
            audience: None,
            require_expiry: false,
        }
    }
}

impl JwtValidators {
    pub fn issuer(mut self, value: impl Into<String>) -> Self {
        self.issuer = Some(value.into());
        self
    }
    pub fn audience(mut self, value: impl Into<String>) -> Self {
        self.audience = Some(value.into());
        self
    }
    pub fn require_expiry(mut self, value: bool) -> Self {
        self.require_expiry = value;
        self
    }
    pub fn clock_skew_seconds(mut self, value: u32) -> Self {
        self.skew = value;
        self
    }
}

enum VerificationKey {
    Hs256(hmac::Key),
    Rs256(Vec<u8>),
}

/// The algorithm is fixed by the trusted configuration, never selected by the request.
pub struct JwtDecoder {
    key: VerificationKey,
    validators: JwtValidators,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    typ: Option<String>,
    crit: Option<Vec<String>>,
    b64: Option<bool>,
}

impl JwtDecoder {
    pub fn hs256(secret: &[u8]) -> Result<Self, JwtError> {
        if secret.len() < 32 {
            return Err(JwtError::WeakKey);
        }
        Ok(Self {
            key: VerificationKey::Hs256(hmac::Key::new(hmac::HMAC_SHA256, secret)),
            validators: JwtValidators::default(),
        })
    }

    /// Configures a trusted DER PKCS#1 `RSAPublicKey` (not a certificate or SPKI envelope).
    /// Verification enforces a minimum 2048-bit modulus and rejects invalid keys.
    pub fn rs256(pkcs1_public_key_der: impl Into<Vec<u8>>) -> Self {
        Self {
            key: VerificationKey::Rs256(pkcs1_public_key_der.into()),
            validators: JwtValidators::default(),
        }
    }

    pub fn validators(mut self, validators: JwtValidators) -> Self {
        self.validators = validators;
        self
    }

    pub fn authenticate(&self, token: &str) -> Result<Authentication, JwtError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| JwtError::Malformed)?;
        self.authenticate_at(
            token,
            i64::try_from(now.as_secs()).map_err(|_| JwtError::Malformed)?,
        )
    }

    pub fn authenticate_at(
        &self,
        token: &str,
        seconds_since_epoch: i64,
    ) -> Result<Authentication, JwtError> {
        if token.len() > 32 * 1024 {
            return Err(JwtError::Malformed);
        }
        let (input, sig) = token.rsplit_once('.').ok_or(JwtError::Malformed)?;
        let (header, payload) = input.split_once('.').ok_or(JwtError::Malformed)?;
        if payload.is_empty() || payload.contains('.') {
            return Err(JwtError::Malformed);
        }
        let header: Header =
            serde_json::from_slice(&decode(header)?).map_err(|_| JwtError::Malformed)?;
        if header
            .typ
            .as_deref()
            .is_some_and(|v| !v.eq_ignore_ascii_case("JWT"))
            || header.crit.is_some()
            || header.b64 == Some(false)
        {
            return Err(JwtError::Malformed);
        }
        let signature = decode(sig)?;
        match &self.key {
            VerificationKey::Hs256(key) if header.alg == "HS256" => {
                hmac::verify(key, input.as_bytes(), &signature)
            }
            VerificationKey::Rs256(key) if header.alg == "RS256" => {
                signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, key)
                    .verify(input.as_bytes(), &signature)
            }
            _ => return Err(JwtError::Algorithm),
        }
        .map_err(|_| JwtError::Signature)?;
        let claims: Map<String, Value> =
            serde_json::from_slice(&decode(payload)?).map_err(|_| JwtError::Malformed)?;
        self.validate(&claims, seconds_since_epoch)?;
        let name = claims
            .get("sub")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut authorities = vec!["FACTOR_BEARER".to_owned()];
        match claims.get("scope").or_else(|| claims.get("scp")) {
            Some(Value::String(scopes)) if !scopes.trim().is_empty() => {
                authorities.extend(
                    scopes
                        .trim_end_matches(' ')
                        .split(' ')
                        .map(|s| format!("SCOPE_{s}")),
                );
            }
            Some(Value::Array(scopes)) => {
                for scope in scopes {
                    authorities.push(format!(
                        "SCOPE_{}",
                        scope.as_str().ok_or(JwtError::Malformed)?
                    ));
                }
            }
            _ => {}
        }
        Ok(Authentication::new(name, authorities).with_jwt_claims(claims))
    }

    fn validate(&self, claims: &Map<String, Value>, now: i64) -> Result<(), JwtError> {
        let get_timestamp = |name| match claims.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value.as_i64().map(Some).ok_or(JwtError::Malformed),
        };
        let leeway = i64::from(self.validators.skew);
        match get_timestamp("exp")? {
            Some(exp) if now.saturating_sub(leeway) > exp => {
                return Err(JwtError::Expired(timestamp(exp)?));
            }
            None if self.validators.require_expiry => return Err(JwtError::MissingExpiry),
            _ => {}
        }
        if let Some(nbf) = get_timestamp("nbf")?
            && now.saturating_add(leeway) < nbf
        {
            return Err(JwtError::NotYetValid(timestamp(nbf)?));
        }
        if let Some(expected) = &self.validators.issuer
            && claims.get("iss").and_then(Value::as_str) != Some(expected)
        {
            return Err(JwtError::Issuer);
        }
        if let Some(expected) = &self.validators.audience {
            let has_audience = match claims.get("aud") {
                Some(Value::String(audience)) => audience == expected,
                Some(Value::Array(audiences)) => audiences
                    .iter()
                    .any(|audience| audience.as_str() == Some(expected)),
                _ => false,
            };
            if !has_audience {
                return Err(JwtError::Audience);
            }
        }
        Ok(())
    }
}

fn decode(value: &str) -> Result<Vec<u8>, JwtError> {
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| JwtError::Malformed)
}

fn timestamp(seconds: i64) -> Result<String, JwtError> {
    chrono::DateTime::from_timestamp(seconds, 0)
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .ok_or(JwtError::Malformed)
}
