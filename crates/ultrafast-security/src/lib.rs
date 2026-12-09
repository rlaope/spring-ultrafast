//! Experimental native Spring Security runtime.
#![forbid(unsafe_code)]

mod authentication;
pub mod boot;
mod chain;
#[doc(hidden)]
pub mod cors;
mod jwt;
mod method;
mod password;
mod session;

pub use chain::{
    AuthorizationRules, BasicLogin, CorsConfig, CsrfConfig, FilterChainProxy, FilterPosition,
    FilterState, FormLogin, HttpSecurity, OncePerRequestFilter, RequestMatcher, SecurityBuildError,
    SecurityError, SecurityFilterChain, SessionCreationPolicy, add_security_headers, strict_path,
};
pub use session::{CsrfError, CsrfToken};

pub use jwt::{JwtDecoder, JwtError, JwtValidators};
pub use method::{MethodExpressionError, PreAuthorize, method_argument};
pub use ultrafast_security_macros::{authentication_principal, pre_authorize};

pub use authentication::{Access, AccessError, Authentication, SecurityContextHolder};
pub use password::{
    AuthenticationError, BcryptPasswordEncoder, BcryptVersion, DelegatingPasswordEncoder,
    InMemoryUsers, PasswordEncoder, PasswordError, UserDetails, UserDetailsService,
    UsernamePasswordAuthentication,
};
