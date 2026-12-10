//! Ports from Spring Security 7.2.0 core authorization tests.
use std::sync::Arc;
use ultrafast_security::{
    Access, Authentication, AuthenticationError, InMemoryUsers, PasswordEncoder, PasswordError,
    UserDetails, UsernamePasswordAuthentication,
};

macro_rules! decision_test {
    ($name:ident, $access:expr, $authorities:expr, $granted:expr) => {
        #[test]
        fn $name() {
            let user = Authentication::new("user", $authorities);
            assert_eq!($access.allows(Some(&user)), $granted);
        }
    };
}

decision_test!(
    has_authority_when_user_has_authority_then_granted_decision,
    Access::has_authority("ADMIN"),
    ["ADMIN", "USER"],
    true
);
decision_test!(
    has_authority_when_user_has_not_authority_then_denied_decision,
    Access::has_authority("ADMIN"),
    ["USER"],
    false
);
decision_test!(
    has_any_role_when_user_has_any_role_then_granted_decision,
    Access::has_any_role(["ADMIN", "USER"]).unwrap(),
    ["ROLE_USER"],
    true
);
decision_test!(
    has_any_role_when_user_has_not_any_role_then_denied_decision,
    Access::has_any_role(["ADMIN", "USER"]).unwrap(),
    ["ROLE_ANONYMOUS"],
    false
);
decision_test!(
    has_any_authority_when_user_has_any_authority_then_granted_decision,
    Access::has_any_authority(["ADMIN", "USER"]).unwrap(),
    ["USER"],
    true
);
decision_test!(
    has_any_authority_when_user_has_not_any_authority_then_denied_decision,
    Access::has_any_authority(["ADMIN", "USER"]).unwrap(),
    ["ANONYMOUS"],
    false
);
decision_test!(
    authenticated_when_user_not_anonymous_and_authenticated_then_granted_decision,
    Access::Authenticated,
    ["ROLE_ADMIN", "ROLE_USER"],
    true
);

#[test]
fn authenticated_when_user_null_then_denied_decision() {
    assert!(!Access::Authenticated.allows(None));
}

// DaoAuthenticationProviderTests supplies NoOpPasswordEncoder as a fixture.
// Only the fixture uses cleartext: the production authentication path is unchanged.
struct NoOpFixture;

impl PasswordEncoder for NoOpFixture {
    fn encode(&self, raw: &str) -> Result<String, PasswordError> {
        Ok(raw.to_owned())
    }

    fn matches(&self, raw: &str, encoded: &str) -> Result<bool, PasswordError> {
        Ok(raw == encoded)
    }
}

fn rod_provider() -> UsernamePasswordAuthentication {
    let users =
        InMemoryUsers::new([UserDetails::new("rod", "koala", ["ROLE_ONE", "ROLE_TWO"])]).unwrap();
    UsernamePasswordAuthentication::new(Arc::new(users), Arc::new(NoOpFixture)).unwrap()
}

#[tokio::test]
async fn test_authenticate_fails_for_incorrect_password_case() {
    assert!(matches!(
        rod_provider().authenticate("rod", "KOala").await,
        Err(AuthenticationError::BadCredentials)
    ));
}

#[tokio::test]
async fn test_authenticate_fails_with_invalid_password() {
    assert!(matches!(
        rod_provider().authenticate("rod", "INVALID_PASSWORD").await,
        Err(AuthenticationError::BadCredentials)
    ));
}
