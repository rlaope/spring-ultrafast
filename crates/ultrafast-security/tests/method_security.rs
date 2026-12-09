use ultrafast_security::{
    Authentication, SecurityContextHolder, SecurityError, authentication_principal, pre_authorize,
};

#[pre_authorize("#s == 'grant'")]
fn do_something_string(s: &str) -> Result<&str, SecurityError> {
    Ok(s)
}

#[tokio::test]
async fn pre_authorize_grants_when_argument_is_grant() {
    SecurityContextHolder::scope(Some(Authentication::new("user", ["ROLE_USER"])), async {
        assert_eq!(do_something_string("grant").unwrap(), "grant");
    })
    .await;
}

#[tokio::test]
async fn pre_authorize_denies_when_argument_is_not_grant() {
    SecurityContextHolder::scope(Some(Authentication::new("user", ["ROLE_USER"])), async {
        assert!(matches!(
            do_something_string("deny"),
            Err(SecurityError::AccessDenied)
        ));
    })
    .await;
}

#[pre_authorize("hasRole('ADMIN') or (isAuthenticated() and authentication.name == #p0)")]
async fn private_account(name: &str) -> Result<String, SecurityError> {
    tokio::task::yield_now().await;
    Ok(name.to_owned())
}

#[authentication_principal(user)]
fn current_name(user: Option<Authentication>) -> Option<String> {
    user.map(|user| user.name().to_owned())
}

#[tokio::test]
async fn method_expression_and_injected_principal_share_request_context() {
    assert!(current_name().is_none());
    assert!(matches!(
        private_account("alice").await,
        Err(SecurityError::AccessDenied)
    ));
    SecurityContextHolder::scope(Some(Authentication::new("alice", ["ROLE_USER"])), async {
        assert_eq!(current_name().as_deref(), Some("alice"));
        assert_eq!(private_account("alice").await.unwrap(), "alice");
        assert!(matches!(
            private_account("bob").await,
            Err(SecurityError::AccessDenied)
        ));
    })
    .await;
    SecurityContextHolder::scope(Some(Authentication::new("ops", ["ROLE_ADMIN"])), async {
        assert_eq!(private_account("bob").await.unwrap(), "bob");
    })
    .await;
}
