use std::sync::Arc;
use ultrafast_security::{
    Access, Authentication, BcryptPasswordEncoder, DelegatingPasswordEncoder, InMemoryUsers,
    PasswordEncoder, SecurityContextHolder, UserDetails, UsernamePasswordAuthentication,
};

#[tokio::test]
async fn password_authentication_verifies_bcrypt_and_rejects_invalid_users() {
    let bcrypt = Arc::new(BcryptPasswordEncoder::new(4).unwrap());
    let encoder = Arc::new(
        DelegatingPasswordEncoder::new("bcrypt", [("bcrypt", bcrypt as Arc<dyn PasswordEncoder>)])
            .unwrap(),
    );
    let hash = encoder.encode("passw\u{9292}rd").unwrap();
    assert!(hash.starts_with("{bcrypt}$2a$04$"));
    assert!(
        !encoder
            .matches("passw\u{9292}rd", &hash[8..])
            .unwrap_or(false)
    );
    assert!(encoder.matches("passw\u{9292}rd", "{other}value").is_err());
    let users = Arc::new(
        InMemoryUsers::new([
            UserDetails::new("user", hash.clone(), ["ROLE_USER"]),
            UserDetails::new("disabled", hash, ["ROLE_USER"]).enabled(false),
        ])
        .unwrap(),
    );
    let provider = UsernamePasswordAuthentication::new(users, encoder).unwrap();
    let authenticated = provider
        .authenticate("user", "passw\u{9292}rd")
        .await
        .unwrap();
    assert_eq!(authenticated.name(), "user");
    assert!(authenticated.has_authority("ROLE_USER"));
    for (name, password) in [
        ("user", "wrong"),
        ("missing", "passw\u{9292}rd"),
        ("disabled", "passw\u{9292}rd"),
    ] {
        assert!(provider.authenticate(name, password).await.is_err());
    }
}

#[test]
fn bcrypt_rejects_passwords_over_seventy_two_utf8_bytes() {
    let encoder = BcryptPasswordEncoder::new(4).unwrap();
    let valid = "あ".repeat(24);
    let hash = encoder.encode(&valid).unwrap();
    assert!(encoder.matches(&valid, &hash).unwrap());
    let too_long = format!("{valid}a");
    assert!(encoder.encode(&too_long).is_err());
    assert!(!encoder.matches(&too_long, &hash).unwrap());
}

#[test]
fn has_role_when_user_has_role_then_granted_decision() {
    let manager = Access::has_role("ADMIN").unwrap();
    let authentication = Authentication::new("user", ["ROLE_ADMIN", "ROLE_USER"]);
    assert!(manager.allows(Some(&authentication)));
}

#[test]
fn has_role_when_user_has_not_role_then_denied_decision() {
    let manager = Access::has_role("ADMIN").unwrap();
    let authentication = Authentication::new("user", ["ROLE_USER"]);
    assert!(!manager.allows(Some(&authentication)));
}

#[test]
fn has_role_when_already_prefixed_is_an_error() {
    let error = Access::has_role("ROLE_USER").unwrap_err();
    assert_eq!(
        error.to_string(),
        "ROLE_USER should not start with ROLE_ since ROLE_ is automatically prepended when using hasRole. Consider using hasAuthority instead."
    );
}

#[tokio::test]
async fn security_context_is_restored_and_isolated_across_tasks() {
    let alice = Authentication::new("alice", ["ROLE_USER"]);
    let bob = Authentication::new("bob", ["ROLE_ADMIN"]);
    let (name, _) = tokio::join!(
        SecurityContextHolder::scope(Some(alice), async {
            let name = || {
                SecurityContextHolder::authentication()
                    .unwrap()
                    .name()
                    .to_owned()
            };
            assert_eq!(name(), "alice");
            SecurityContextHolder::scope(Some(bob), async {
                assert_eq!(name(), "bob");
                tokio::task::yield_now().await;
                assert_eq!(name(), "bob");
            })
            .await;
            name()
        }),
        async {
            tokio::task::yield_now().await;
            assert!(SecurityContextHolder::authentication().is_none());
        }
    );
    assert_eq!(name, "alice");
    assert!(SecurityContextHolder::authentication().is_none());
}
