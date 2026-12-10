//! Ports from Spring Security 7.2.0's servlet authorization configuration tests.
use ultrafast_security::{
    Access, Authentication, FilterPosition, HttpSecurity, OncePerRequestFilter,
};
use ultrafast_webmvc::{Request, Response};

async fn get_status(access: Access, basic: bool, authority: Option<&'static str>) -> u16 {
    let mut security = HttpSecurity::new();
    if basic {
        security = security.http_basic(|basic| basic);
    }
    // Spring's MockMvc `user("user")` installs an authenticated principal before authorization.
    if let Some(authority) = authority {
        security = security.add_filter_before(
            OncePerRequestFilter::new("mockMvcUser", move |_, state| {
                state.set_authentication(Authentication::new("user", [authority]));
                Ok(())
            }),
            FilterPosition::UsernamePasswordAuthentication,
        );
    }
    let chain = security
        .authorize_http_requests(|rules| rules.any_request(access))
        .unwrap()
        .build()
        .unwrap();
    chain
        .handle(Request::get("/"), |_| async { Response::new() })
        .await
        .status()
        .value()
}

macro_rules! get_test {
    ($name:ident, $access:expr, $basic:expr, $authority:expr, $status:expr) => {
        #[tokio::test]
        async fn $name() {
            assert_eq!(get_status($access, $basic, $authority).await, $status);
        }
    };
}

get_test!(
    get_when_has_authority_role_user_configured_and_authority_is_role_user_then_responds_with_ok,
    Access::has_authority("ROLE_USER"),
    true,
    Some("ROLE_USER"),
    200
);
get_test!(get_when_has_authority_role_user_configured_and_authority_is_role_admin_then_responds_with_forbidden, Access::has_authority("ROLE_USER"), true, Some("ROLE_ADMIN"), 403);
get_test!(
    get_when_has_authority_role_user_configured_and_no_authority_then_responds_with_unauthorized,
    Access::has_authority("ROLE_USER"),
    true,
    None,
    401
);
get_test!(get_when_authority_role_user_or_admin_required_and_authority_is_role_admin_then_responds_with_ok, Access::has_any_authority(["ROLE_USER", "ROLE_ADMIN"]).unwrap(), true, Some("ROLE_ADMIN"), 200);
get_test!(get_when_authority_role_user_or_admin_required_and_authority_is_role_other_then_responds_with_forbidden, Access::has_any_authority(["ROLE_USER", "ROLE_ADMIN"]).unwrap(), true, Some("ROLE_OTHER"), 403);
get_test!(
    get_when_has_role_user_configured_and_role_is_user_then_responds_with_ok,
    Access::has_role("USER").unwrap(),
    false,
    Some("ROLE_USER"),
    200
);
get_test!(
    get_when_has_role_user_configured_and_role_is_admin_then_responds_with_forbidden,
    Access::has_role("USER").unwrap(),
    false,
    Some("ROLE_ADMIN"),
    403
);
get_test!(
    get_when_role_user_or_admin_configured_and_role_is_admin_then_responds_with_ok,
    Access::has_any_role(["USER", "ADMIN"]).unwrap(),
    false,
    Some("ROLE_ADMIN"),
    200
);
get_test!(
    get_when_role_user_or_admin_configured_and_role_is_other_then_responds_with_forbidden,
    Access::has_any_role(["USER", "ADMIN"]).unwrap(),
    false,
    Some("ROLE_OTHER"),
    403
);
get_test!(
    get_when_deny_all_configured_and_no_user_then_responds_with_unauthorized,
    Access::DenyAll,
    true,
    None,
    401
);
get_test!(
    get_when_deny_all_configured_and_user_logged_in_then_responds_with_forbidden,
    Access::DenyAll,
    true,
    Some("ROLE_USER"),
    403
);
get_test!(
    get_when_permit_all_configured_and_no_user_then_responds_with_ok,
    Access::PermitAll,
    false,
    None,
    200
);
get_test!(
    get_when_permit_all_configured_and_user_logged_in_then_responds_with_ok,
    Access::PermitAll,
    false,
    Some("ROLE_USER"),
    200
);
get_test!(
    get_when_any_request_authenticated_configured_and_user_logged_in_then_responds_with_ok,
    Access::Authenticated,
    true,
    Some("ROLE_USER"),
    200
);
