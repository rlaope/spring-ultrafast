//! hello-web: the Rust side of the `difftest/java/hello-web` differential test. Every
//! controller, advice and interceptor here mirrors a class of the Spring Boot app.
//!
//! Run: `cargo run -p hello-web` (port from `server.port`, default 8080; also
//! `--server.port=18081` or `SERVER_PORT=18081`). Static files come from `static/`
//! (`spring.web.resources.static-locations`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ultrafast::application;
use ultrafast::web::{HttpStatus, ProblemDetail, ResponseEntity};
use ultrafast_webmvc::{
    HandlerError, HandlerInterceptor, HandlerMethod, InterceptorRegistry, MappedInterceptor,
    Request, Response, WebMvcConfigurer,
};
// `#[get_mapping]`, `#[exception_handler]`, ... are read by the controller macros, so only the
// stereotype attributes are imported.
use ultrafast_webmvc::{rest_controller, rest_controller_advice};
use validator::Validate;

/// Spring: `HelloController`.
#[rest_controller]
pub struct HelloController;

#[rest_controller]
impl HelloController {
    /// Query parameter with a default value, plain text response.
    #[get_mapping("/hello")]
    fn hello(&self, #[request_param(default_value = "World")] name: String) -> String {
        format!("Hello, {name}!")
    }

    /// Path variable, JSON response.
    #[get_mapping("/greet/{name}")]
    fn greet(&self, #[path_variable] name: String) -> Value {
        json!({ "greeting": format!("Hello, {name}!"), "length": name.encode_utf16().count() })
    }

    /// Required, converted query parameters.
    #[get_mapping("/add")]
    fn add(&self, #[request_param] a: i32, #[request_param] b: i32) -> Value {
        json!({ "a": a, "b": b, "sum": a.wrapping_add(b) })
    }

    /// Request header echo (required header plus one with a default).
    #[get_mapping("/echo/headers")]
    fn echo_headers(
        &self,
        #[request_header("X-Request-Id")] request_id: String,
        #[request_header(value = "Accept-Language", default_value = "en")] language: String,
    ) -> Value {
        json!({ "requestId": request_id, "language": language })
    }

    /// Cookie value with a default.
    #[get_mapping("/cookie")]
    fn cookie(
        &self,
        #[cookie_value(value = "session", default_value = "none")] session: String,
    ) -> Value {
        json!({ "session": session })
    }

    /// Handled by the advice's `IllegalState` handler.
    #[get_mapping("/boom")]
    fn boom(&self) -> Result<String, IllegalState> {
        Err(IllegalState("the boom endpoint always fails".into()))
    }
}

/// Spring: `java.lang.IllegalStateException`.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct IllegalState(pub String);

/// Spring: `UserNotFoundException`.
#[derive(Debug, thiserror::Error)]
#[error("User {0} does not exist")]
pub struct UserNotFound(pub i64);

/// Spring: `UserController.NewUser` with Bean Validation constraints.
#[derive(Debug, Deserialize, Validate)]
pub struct NewUser {
    #[validate(length(min = 1, max = 20), custom(function = "not_blank"))]
    name: String,
    #[validate(email, custom(function = "not_blank"))]
    email: String,
    #[validate(range(min = 0, max = 150))]
    age: i32,
}

/// `@NotBlank`: at least one non-whitespace character.
fn not_blank(s: &str) -> Result<(), validator::ValidationError> {
    if s.trim().is_empty() {
        Err(validator::ValidationError::new("NotBlank"))
    } else {
        Ok(())
    }
}

/// Spring: `UserController.User`.
#[derive(Debug, Clone, Serialize)]
pub struct User {
    id: i64,
    name: String,
    email: String,
    age: i32,
}

/// Spring: `UserController` (`@RequestMapping("/users")`).
#[rest_controller]
#[request_mapping("/users")]
pub struct UserController {
    #[default(AtomicI64::new(1))]
    ids: AtomicI64,
    #[default(RwLock::new(HashMap::from([(1, User { id: 1, name: "alice".into(), email: "alice@example.com".into(), age: 30 })])))]
    users: RwLock<HashMap<i64, User>>,
}

#[rest_controller]
impl UserController {
    /// JSON body with validation; 201 with a `Location` header.
    #[post_mapping]
    fn create(
        &self,
        #[valid]
        #[request_body]
        body: NewUser,
    ) -> ResponseEntity<User> {
        let id = self.ids.fetch_add(1, Ordering::SeqCst) + 1;
        let user = User {
            id,
            name: body.name,
            email: body.email,
            age: body.age,
        };
        self.users.write().expect("lock").insert(id, user.clone());
        ResponseEntity::created(&format!("/users/{id}")).body(user)
    }

    /// Path variable converted to a number; unknown ids go to the advice (404).
    #[get_mapping("/{id}")]
    fn get(&self, #[path_variable] id: i64) -> Result<User, UserNotFound> {
        self.users
            .read()
            .expect("lock")
            .get(&id)
            .cloned()
            .ok_or(UserNotFound(id))
    }
}

/// Spring: `GlobalExceptionHandler` (`@RestControllerAdvice`).
#[rest_controller_advice]
pub struct GlobalExceptionHandler;

#[rest_controller_advice]
impl GlobalExceptionHandler {
    /// Custom exception -> RFC 9457 problem detail.
    #[exception_handler]
    fn user_not_found(&self, e: &UserNotFound) -> ProblemDetail {
        let mut pd = ProblemDetail::for_status_and_detail(HttpStatus::NOT_FOUND, &e.to_string());
        pd.set_title("User not found");
        pd.set_property("userId", e.0);
        pd
    }

    /// Custom exception -> custom JSON body and status.
    #[exception_handler]
    fn conflict(&self, e: &IllegalState) -> ResponseEntity<Map<String, Value>> {
        let mut body = Map::new();
        body.insert("error".into(), "conflict".into());
        body.insert("message".into(), e.0.clone().into());
        ResponseEntity::status(HttpStatus::CONFLICT).body(body)
    }
}

/// Spring: the anonymous `HandlerInterceptor` in `WebConfig`.
struct HelloInterceptor;

impl HandlerInterceptor for HelloInterceptor {
    fn pre_handle(
        &self,
        _req: &Request,
        res: &mut Response,
        _h: &HandlerMethod,
    ) -> Result<bool, HandlerError> {
        res.set_header("Hello-Interceptor", "pre");
        Ok(true)
    }
}

/// Spring: `WebConfig implements WebMvcConfigurer`.
#[ultrafast::component(provides(dyn WebMvcConfigurer))]
pub struct WebConfig;

impl WebMvcConfigurer for WebConfig {
    fn add_interceptors(&self, registry: &mut InterceptorRegistry) {
        registry.add(
            MappedInterceptor::new(Arc::new(HelloInterceptor)).add_path_patterns(&["/users/**"]),
        );
    }
}

/// Spring Boot: `HelloWebApplication`.
#[application]
pub struct HelloWebApplication;

#[tokio::main]
async fn main() {
    if let Err(e) = ultrafast::context::run::<HelloWebApplication>().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
