use std::{convert::Infallible, sync::Arc};

use http_body_util::{BodyExt, Limited};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use serde_json::json;
use tokio::net::TcpListener;
use ultrafast_security::{
    Access, BcryptPasswordEncoder, CsrfToken, FilterChainProxy, HttpSecurity, InMemoryUsers,
    JwtDecoder, PasswordEncoder, RequestMatcher, SecurityContextHolder, SessionCreationPolicy,
    UserDetails, UsernamePasswordAuthentication,
};
use ultrafast_webmvc::{
    Request, Response,
    server::{to_hyper, to_request},
};

async fn app(request: Request) -> Response {
    let mut response = Response::new();
    match request.path() {
        "/ready" => response.set_body("ready"),
        "/csrf" => match CsrfToken::from_request(&request).and_then(|token| token.value().ok()) {
            Some(token) => {
                response.set_header("Content-Type", "application/json");
                response.set_body(json!({"token":token, "parameterName":CsrfToken::PARAMETER_NAME, "headerName":CsrfToken::HEADER_NAME}).to_string());
            }
            None => response.set_status(500u16),
        },
        "/who" | "/admin" | "/write" | "/api/who" => {
            match SecurityContextHolder::authentication() {
                Some(auth) => response.set_body(auth.name().to_owned()),
                None => response.set_status(500u16),
            }
        }
        _ => response.set_status(404u16),
    }
    response
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port: u16 = std::env::args()
        .nth(1)
        .ok_or("expected a loopback port")?
        .parse()?;
    let encoder = Arc::new(BcryptPasswordEncoder::new(4)?);
    let users = Arc::new(InMemoryUsers::new([UserDetails::new(
        "alice",
        encoder.encode("fixture-password")?,
        ["ROLE_USER"],
    )])?);
    let provider = UsernamePasswordAuthentication::new(users, encoder)?;
    let jwt = JwtDecoder::hs256(b"spring-ultrafast-twin-only-key-123456")?;
    let api = HttpSecurity::new()
        .security_matcher(RequestMatcher::path("/api/**")?)
        .oauth2_resource_server_jwt(jwt)
        .csrf(|csrf| csrf.disable())
        .session_creation_policy(SessionCreationPolicy::Stateless)
        .authorize_http_requests(|rules| rules.any_request(Access::has_authority("SCOPE_read")))?
        .build()?;
    let site = HttpSecurity::new()
        .authentication_provider(provider)
        .form_login(|form| form.default_success_url("/who"))
        .authorize_http_requests(|rules| {
            rules
                .request_matcher(RequestMatcher::path("/csrf")?, Access::PermitAll)?
                .request_matcher(RequestMatcher::path("/ready")?, Access::PermitAll)?
                .request_matcher(
                    RequestMatcher::path("/admin")?,
                    Access::has_role("ADMIN").map_err(|e| {
                        ultrafast_security::SecurityBuildError::Configuration(e.to_string())
                    })?,
                )?
                .any_request(Access::Authenticated)
        })?
        .build()?;
    let chain = Arc::new(FilterChainProxy::new(vec![api, site]));
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    loop {
        let (stream, _) = listener.accept().await?;
        let chain = Arc::clone(&chain);
        tokio::spawn(async move {
            let service = service_fn(|request: hyper::Request<Incoming>| {
                let chain = Arc::clone(&chain);
                async move {
                    let (parts, body) = request.into_parts();
                    let response = if let Ok(body) = Limited::new(body, 64 * 1024).collect().await {
                        chain.handle(to_request(parts, body.to_bytes()), app).await
                    } else {
                        let mut response = Response::new();
                        response.set_status(413u16);
                        response
                    };
                    Ok::<_, Infallible>(to_hyper(response))
                }
            });
            if let Err(error) = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
            {
                eprintln!("connection error: {error}");
            }
        });
    }
}
