//! Experimental native Spring Security runtime.
#![forbid(unsafe_code)]

mod authentication;
mod password;

pub use authentication::{Access, AccessError, Authentication, SecurityContextHolder};
pub use password::{
    AuthenticationError, BcryptPasswordEncoder, BcryptVersion, DelegatingPasswordEncoder,
    InMemoryUsers, PasswordEncoder, PasswordError, UserDetails, UserDetailsService,
    UsernamePasswordAuthentication,
};
