use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::hmac;
use serde_json::json;
use ultrafast_security::{JwtDecoder, JwtError, JwtValidators};

const TEST_KEY: &[u8] = b"spring-ultrafast-twin-only-key-123456";

#[test]
fn verifies_rs256_signed_by_openssl() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/rs256.json")).unwrap();
    let key = B64.decode(fixture["public_der"].as_str().unwrap()).unwrap();
    let token = fixture["token"].as_str().unwrap();
    let authentication = JwtDecoder::rs256(key).authenticate_at(token, 500).unwrap();
    assert_eq!(authentication.name(), "rsa-user");
    assert!(authentication.has_authority("SCOPE_read"));
    assert!(matches!(
        JwtDecoder::hs256(TEST_KEY)
            .unwrap()
            .authenticate_at(token, 500),
        Err(JwtError::Algorithm)
    ));
}

fn sign(claims: serde_json::Value) -> String {
    let input = format!(
        "{}.{}",
        B64.encode(br#"{"alg":"HS256"}"#),
        B64.encode(claims.to_string())
    );
    let mac = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, TEST_KEY),
        input.as_bytes(),
    );
    format!("{input}.{}", B64.encode(mac.as_ref()))
}

#[test]
fn validates_signed_claims_and_maps_scope_before_scp() {
    let decoder = JwtDecoder::hs256(TEST_KEY)
        .unwrap()
        .validators(JwtValidators::default().issuer("issuer").audience("web"));
    let token = sign(
        json!({"sub":"alice", "exp":110, "nbf":90, "iss":"issuer", "aud":["web"], "scope":"read write", "scp":["other"]}),
    );
    let auth = decoder.authenticate_at(&token, 100).unwrap();
    assert_eq!(auth.name(), "alice");
    assert!(auth.has_authority("SCOPE_read"));
    assert!(auth.has_authority("SCOPE_write"));
    assert!(!auth.has_authority("SCOPE_other"));
    assert_eq!(auth.jwt_claims().unwrap()["iss"], "issuer");
}

#[test]
fn denies_wrong_signing_key_issuer_audience_and_timestamp() {
    let other = JwtDecoder::hs256(b"a different 256-bit test-only key here").unwrap();
    let decoder = JwtDecoder::hs256(TEST_KEY)
        .unwrap()
        .validators(JwtValidators::default().issuer("good").audience("app"));
    let token = sign(json!({"sub":"alice", "iss":"good", "aud":"app", "exp":100, "nbf":90}));
    assert!(matches!(
        other.authenticate_at(&token, 100),
        Err(JwtError::Signature)
    ));
    assert!(matches!(
        decoder.authenticate_at(&token, 161),
        Err(JwtError::Expired(_))
    ));
    assert!(matches!(
        decoder.authenticate_at(&token, 29),
        Err(JwtError::NotYetValid(_))
    ));
    assert!(matches!(
        decoder.authenticate_at(&sign(json!({"iss":"bad", "aud":"app"})), 100),
        Err(JwtError::Issuer)
    ));
    assert!(matches!(
        decoder.authenticate_at(&sign(json!({"iss":"good", "aud":"other"})), 100),
        Err(JwtError::Audience)
    ));
    assert!(JwtDecoder::hs256(b"short").is_err());
}
