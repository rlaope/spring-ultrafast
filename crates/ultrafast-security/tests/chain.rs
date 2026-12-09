use ultrafast_security::{
    Access, Authentication, HttpSecurity, RequestMatcher, SecurityContextHolder,
};
use ultrafast_web::{HttpHeaders, HttpMethod};
use ultrafast_webmvc::{Request, Response};

async fn ok(_: Request) -> Response {
    let mut res = Response::new();
    if let Some(user) = SecurityContextHolder::authentication() {
        res.set_body(user.name().to_owned());
    }
    res
}

#[test]
fn authorize_http_requests_rejects_empty_configuration() {
    let result = HttpSecurity::new()
        .authorize_http_requests(Ok)
        .unwrap()
        .build();
    assert!(
        result
            .err()
            .unwrap()
            .to_string()
            .contains("At least one mapping is required")
    );
}

#[tokio::test]
async fn any_request_authenticated_with_no_user_is_unauthorized() {
    let chain = HttpSecurity::new()
        .http_basic(|basic| basic)
        .authorize_http_requests(|rules| rules.any_request(Access::Authenticated))
        .unwrap()
        .build()
        .unwrap();
    let response = chain.handle(Request::get("/"), ok).await;
    assert_eq!(response.status().value(), 401);
    assert_eq!(
        response.headers().get_first("WWW-Authenticate"),
        Some("Basic realm=\"Realm\"")
    );
}

#[tokio::test]
async fn ordered_rules_check_first_match_and_deny_no_match() {
    let chain = HttpSecurity::new()
        .authorize_http_requests(|rules| {
            rules
                .request_matcher(RequestMatcher::path("/first").unwrap(), Access::PermitAll)?
                .request_matcher(RequestMatcher::path("/first").unwrap(), Access::DenyAll)
        })
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(
        chain
            .handle(Request::get("/first"), ok)
            .await
            .status()
            .value(),
        200
    );
    assert_eq!(
        chain
            .handle(Request::get("/other"), ok)
            .await
            .status()
            .value(),
        403
    );
}

#[tokio::test]
async fn csrf_protects_unsafe_methods_even_when_permit_all() {
    let chain = HttpSecurity::new()
        .authorize_http_requests(|rules| rules.any_request(Access::PermitAll))
        .unwrap()
        .build()
        .unwrap();
    for method in [
        "GET", "HEAD", "TRACE", "OPTIONS", "POST", "PUT", "PATCH", "DELETE",
    ] {
        let req = Request::new(
            HttpMethod::value_of(method),
            "/",
            HttpHeaders::new(),
            Default::default(),
        );
        let expected = if ["GET", "HEAD", "TRACE", "OPTIONS"].contains(&method) {
            200
        } else {
            403
        };
        assert_eq!(
            chain.handle(req, ok).await.status().value(),
            expected,
            "{method}"
        );
    }
}

#[tokio::test]
async fn custom_authentication_is_scoped_and_runs_once_before_authorization() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use ultrafast_security::{FilterPosition, FilterState, OncePerRequestFilter};
    let count = Arc::new(AtomicUsize::new(0));
    let filter_count = Arc::clone(&count);
    let filter = OncePerRequestFilter::new("custom", move |_, state: &mut FilterState| {
        filter_count.fetch_add(1, Ordering::SeqCst);
        state.set_authentication(Authentication::new("custom", ["ROLE_USER"]));
        Ok(())
    });
    let chain = HttpSecurity::new()
        .add_filter_before(
            filter.clone(),
            FilterPosition::UsernamePasswordAuthentication,
        )
        .add_filter_before(filter, FilterPosition::UsernamePasswordAuthentication)
        .authorize_http_requests(|rules| rules.any_request(Access::has_role("USER").unwrap()))
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(
        chain.handle(Request::get("/"), ok).await.body_text(),
        "custom"
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(SecurityContextHolder::authentication().is_none());
}

#[tokio::test]
async fn cors_preflight_runs_before_authentication_and_checks_origin() {
    let mut cors = ultrafast_web::CorsConfiguration::new();
    cors.add_allowed_origin("https://ui.example");
    cors.set_allowed_methods(Some(vec!["POST"]));
    cors.add_allowed_header("X-CSRF-TOKEN");
    cors.set_allow_credentials(Some(true));
    let chain = HttpSecurity::new()
        .cors(|spec| spec.configuration(cors))
        .authorize_http_requests(|rules| rules.any_request(Access::Authenticated))
        .unwrap()
        .build()
        .unwrap();
    for (origin, status) in [("https://ui.example", 200), ("https://other.example", 403)] {
        let mut headers = HttpHeaders::new();
        headers.set("Origin", origin);
        headers.set("Access-Control-Request-Method", "POST");
        headers.set("Access-Control-Request-Headers", "X-CSRF-TOKEN");
        let request = Request::new(HttpMethod::OPTIONS, "/", headers, Default::default());
        let response = chain
            .handle(request, |_| async {
                panic!("preflight must not reach handler")
            })
            .await;
        assert_eq!(response.status().value(), status);
        if status == 200 {
            assert_eq!(
                response.headers().get_first("Access-Control-Allow-Origin"),
                Some(origin)
            );
            assert_eq!(
                response
                    .headers()
                    .get_first("Access-Control-Allow-Credentials"),
                Some("true")
            );
        } else {
            assert!(
                response
                    .headers()
                    .get_first("Access-Control-Allow-Origin")
                    .is_none()
            );
        }
    }
}
