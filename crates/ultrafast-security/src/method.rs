use std::{any::Any, sync::Arc};

use ultrafast_expression::{
    EvaluationContext, ExpressionException, SpelExpression, SpelObject, SpelResult, Value,
};

use crate::{Authentication, SecurityContextHolder, SecurityError};

#[derive(Debug, thiserror::Error)]
#[error("invalid PreAuthorize SpEL: {0}")]
pub struct MethodExpressionError(#[from] ExpressionException);

/// Parsed method authorization expression. Generated methods should use the
/// [`crate::pre_authorize`] macro so unsupported SpEL is rejected at compile time.
pub struct PreAuthorize(SpelExpression);

impl PreAuthorize {
    pub fn compile(expression: &str) -> Result<Self, MethodExpressionError> {
        Ok(Self(ultrafast_expression::parse(expression)?))
    }

    pub fn check<'a>(
        &self,
        arguments: impl IntoIterator<Item = (&'a str, Value)>,
    ) -> Result<(), SecurityError> {
        let context = EvaluationContext::simple_read_only();
        let authentication = SecurityContextHolder::authentication();
        context.set_root_object(Value::object(Arc::new(SecurityExpressionRoot(
            authentication,
        ))));
        for (name, argument) in arguments {
            context.set_variable(name, argument);
        }
        match self.0.get_value_in(&context) {
            Ok(Value::Bool(true)) => Ok(()),
            Ok(Value::Bool(false)) => Err(SecurityError::AccessDenied),
            _ => Err(SecurityError::InvalidExpression),
        }
    }
}

#[doc(hidden)]
pub fn method_argument<T: Clone + Into<Value>>(value: &T) -> Value {
    value.clone().into()
}

struct SecurityExpressionRoot(Option<Authentication>);
struct AuthenticationView(Option<Authentication>);
struct PrincipalView(Authentication);

fn principal(user: Option<&Authentication>) -> Value {
    user.map_or_else(
        || "anonymousUser".into(),
        |user| Value::object(Arc::new(PrincipalView(user.clone()))),
    )
}

impl SpelObject for SecurityExpressionRoot {
    fn type_name(&self) -> &str {
        "org.springframework.security.access.expression.SecurityExpressionRoot"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        match name {
            "authentication" => Some(Value::object(Arc::new(AuthenticationView(self.0.clone())))),
            "principal" => Some(principal(self.0.as_ref())),
            _ => None,
        }
    }
    fn invoke(&self, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
        let authorities = || -> SpelResult<Vec<&str>> {
            args.iter()
                .map(|arg| {
                    arg.as_str()
                        .ok_or_else(|| ExpressionException::new("authority must be a string"))
                })
                .collect()
        };
        let result = match (name, args) {
            ("permitAll", []) => Ok(true),
            ("denyAll" | "isRememberMe", []) => Ok(false),
            ("isAuthenticated" | "isFullyAuthenticated", []) => Ok(self.0.is_some()),
            ("isAnonymous", []) => Ok(self.0.is_none()),
            ("hasRole" | "hasAuthority", [_]) | ("hasAnyRole" | "hasAnyAuthority", [_, ..]) => {
                authorities().map(|values| {
                    values.iter().any(|value| {
                        let prefixed;
                        let authority = if matches!(name, "hasRole" | "hasAnyRole")
                            && !value.starts_with("ROLE_")
                        {
                            prefixed = format!("ROLE_{value}");
                            &prefixed
                        } else {
                            *value
                        };
                        self.0
                            .as_ref()
                            .map_or(authority == "ROLE_ANONYMOUS", |user| {
                                user.has_authority(authority)
                            })
                    })
                })
            }
            _ => return None,
        };
        Some(result.map(Value::Bool))
    }
}

impl SpelObject for AuthenticationView {
    fn type_name(&self) -> &str {
        "org.springframework.security.core.Authentication"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        match name {
            "name" => Some(
                self.0
                    .as_ref()
                    .map_or("anonymousUser", Authentication::name)
                    .into(),
            ),
            "principal" => Some(principal(self.0.as_ref())),
            "authorities" => Some(Value::list(self.0.as_ref().map_or_else(
                || vec!["ROLE_ANONYMOUS".into()],
                |user| {
                    user.authorities()
                        .iter()
                        .cloned()
                        .map(Value::from)
                        .collect()
                },
            ))),
            "authenticated" => Some(Value::Bool(true)),
            _ => None,
        }
    }
}

impl SpelObject for PrincipalView {
    fn type_name(&self) -> &str {
        if self.0.jwt_claims().is_some() {
            "org.springframework.security.oauth2.jwt.Jwt"
        } else {
            "org.springframework.security.core.userdetails.User"
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        if let Some(claims) = self.0.jwt_claims() {
            return match name {
                "claims" => Some(Value::from(serde_json::Value::Object(claims.clone()))),
                "subject" => claims.get("sub").cloned().map(Value::from),
                _ => None,
            };
        }
        match name {
            "username" => Some(self.0.name().into()),
            "authorities" => Some(Value::list(
                self.0
                    .authorities()
                    .iter()
                    .cloned()
                    .map(Value::from)
                    .collect(),
            )),
            _ => None,
        }
    }
}
