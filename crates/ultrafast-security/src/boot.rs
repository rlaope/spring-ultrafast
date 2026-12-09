//! Native Spring Boot bean registration. The servlet host must wrap the dispatcher with
//! the registered `FilterChainProxy`; registering a bean alone does not protect HTTP traffic.

use std::sync::Arc;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::rand::{SecureRandom, SystemRandom};
use ultrafast_boot::{AutoConfiguration, BeanSelector, BootError, Condition, Plan, WebApplication};
use ultrafast_context::{BeanDefinition, BeansError, StandardEnvironment};

use crate::{
    Access, BcryptPasswordEncoder, FilterChainProxy, HttpSecurity, InMemoryUsers, PasswordEncoder,
    UserDetails, UsernamePasswordAuthentication,
};

pub fn register(plan: Plan) -> Plan {
    plan.configuration(security_configuration())
}

/// The translator supplies the Java or configuration source location used by Boot preflight.
pub fn register_at(plan: Plan, file: impl Into<String>, line: usize) -> Plan {
    plan.configuration(security_configuration().origin(file, line))
}

fn security_configuration() -> AutoConfiguration {
    AutoConfiguration::new("org.springframework.boot.security.autoconfigure.web.servlet.ServletWebSecurityAutoConfiguration", || vec![
        BeanDefinition::builder::<FilterChainProxy>("springSecurityFilterChain").factory(|factory| {
            let environment = factory.inject::<StandardEnvironment>(None, None)?;
            default_chain(&environment).map(Arc::new).map_err(|err| BeansError::User(Box::new(err)))
        }).build(),
    ]).when(Condition::Web(Some(WebApplication::Servlet)))
        .when(Condition::MissingBeans(vec![BeanSelector::of::<FilterChainProxy>()]))
        .validate_at_build(|environment| Settings::read(environment).map(|_| ()))
}

struct Settings {
    username: String,
    password: Option<String>,
    roles: Vec<String>,
    context_path: String,
}

impl Settings {
    fn read(environment: &StandardEnvironment) -> Result<Self, BootError> {
        for option in [
            "oauth2.resourceserver.jwt.issuer-uri",
            "oauth2.resourceserver.jwt.jwk-set-uri",
            "oauth2.resourceserver.jwt.public-key-location",
            "oauth2.resourceserver.jwt.jws-algorithms",
            "oauth2.resourceserver.jwt.audiences",
            "oauth2.resourceserver.opaquetoken.introspection-uri",
            "filter.order",
            "filter.dispatcher-types",
        ] {
            let key = format!("spring.security.{option}");
            if environment.contains_property(&key) {
                return Err(BootError::Config(format!(
                    "security option {key} is not supported by native Security auto-configuration"
                )));
            }
        }
        let username = environment.get_property_or("spring.security.user.name", "user")?;
        if username.is_empty() || username.contains(':') {
            return Err(BootError::Config(
                "spring.security.user.name is invalid".into(),
            ));
        }
        let roles = environment
            .get_property_vec::<String>("spring.security.user.roles")?
            .unwrap_or_else(|| vec!["USER".into()]);
        if roles
            .iter()
            .any(|role| role.is_empty() || role.starts_with("ROLE_"))
        {
            return Err(BootError::Config(
                "spring.security.user.roles requires unprefixed role names".into(),
            ));
        }
        let password = environment.get_property("spring.security.user.password")?;
        if password.as_deref().is_some_and(|password| {
            if password.starts_with('{') {
                !password.strip_prefix("{bcrypt}").is_some_and(|hash| {
                    hash.len() == 60
                        && ["$2a$", "$2b$", "$2y$"]
                            .iter()
                            .any(|prefix| hash.starts_with(prefix))
                })
            } else {
                password.len() > 72
            }
        }) {
            return Err(BootError::Config("spring.security.user.password requires plaintext up to 72 UTF-8 bytes or a {bcrypt} value".into()));
        }
        let context_path = environment.get_property_or("server.servlet.context-path", "")?;
        Ok(Self {
            username,
            password,
            roles,
            context_path,
        })
    }
}

fn default_chain(environment: &StandardEnvironment) -> Result<FilterChainProxy, BootError> {
    let options = Settings::read(environment)?;
    let encoder = Arc::new(BcryptPasswordEncoder::default());
    let password = match options.password.filter(|password| !password.is_empty()) {
        Some(password) => password,
        None => {
            let mut secret = [0u8; 24];
            SystemRandom::new()
                .fill(&mut secret)
                .map_err(|_| BootError::Config("generated Security password unavailable".into()))?;
            let password = URL_SAFE_NO_PAD.encode(secret);
            log::warn!(target: "org.springframework.boot.security.autoconfigure.UserDetailsServiceAutoConfiguration", "Using generated security password for development only: {password}");
            password
        }
    };
    let encoded = match password.strip_prefix("{bcrypt}") {
        Some(encoded) => encoded.to_owned(),
        None => encoder.encode(&password).map_err(runtime_error)?,
    };
    let users = Arc::new(
        InMemoryUsers::new([UserDetails::new(
            options.username,
            encoded,
            options.roles.into_iter().map(|role| format!("ROLE_{role}")),
        )])
        .map_err(runtime_error)?,
    );
    let provider = UsernamePasswordAuthentication::new(users, encoder).map_err(runtime_error)?;
    let chain = HttpSecurity::new()
        .servlet_context_path(options.context_path)
        .authentication_provider(provider)
        .form_login(|form| form)
        .http_basic(|basic| basic)
        .authorize_http_requests(|rules| rules.any_request(Access::Authenticated))
        .and_then(HttpSecurity::build)
        .map_err(runtime_error)?;
    Ok(FilterChainProxy::new(vec![chain]))
}

fn runtime_error(error: impl std::fmt::Display) -> BootError {
    BootError::Config(error.to_string())
}
