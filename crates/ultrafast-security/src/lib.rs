//! Experimental native Spring Security runtime.
#![forbid(unsafe_code)]

mod authentication;
mod chain;
mod cors;
mod jwt;
mod password;
mod session;

pub use chain::{
    AuthorizationRules, BasicLogin, CorsConfig, CsrfConfig, FilterChainProxy, FilterPosition,
    FilterState, FormLogin, HttpSecurity, OncePerRequestFilter, RequestMatcher, SecurityBuildError,
    SecurityError, SecurityFilterChain, SessionCreationPolicy,
};
pub use session::{CsrfError, CsrfToken};

pub use jwt::{JwtDecoder, JwtError, JwtValidators};

pub use authentication::{Access, AccessError, Authentication, SecurityContextHolder};
pub use password::{
    AuthenticationError, BcryptPasswordEncoder, BcryptVersion, DelegatingPasswordEncoder,
    InMemoryUsers, PasswordEncoder, PasswordError, UserDetails, UserDetailsService,
    UsernamePasswordAuthentication,
};
