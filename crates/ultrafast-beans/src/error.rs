//! Bean errors. Every `Display` starts with the name of the Spring exception it mirrors.

use ultrafast_core::BoxError;

/// Spring: `org.springframework.beans.BeansException` and its subclasses.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BeansError {
    /// Spring: `org.springframework.beans.factory.NoSuchBeanDefinitionException`.
    #[error("NoSuchBeanDefinitionException: {message}")]
    NoSuchBeanDefinition {
        /// Bean name, when the lookup was by name.
        name: Option<String>,
        /// Type name, when the lookup was by type.
        type_name: Option<&'static str>,
        /// Full message (Spring wording).
        message: String,
    },
    /// Spring: `org.springframework.beans.factory.NoUniqueBeanDefinitionException`.
    #[error(
        "NoUniqueBeanDefinitionException: No qualifying bean of type '{type_name}' available: {detail}"
    )]
    NoUniqueBeanDefinition {
        /// Requested type.
        type_name: &'static str,
        /// Matching bean names.
        candidates: Vec<String>,
        /// Detail text (Spring wording).
        detail: String,
    },
    /// Spring: `org.springframework.beans.factory.BeanCurrentlyInCreationException`.
    #[error(
        "BeanCurrentlyInCreationException: Error creating bean with name '{name}': Requested bean is currently in creation: Is there an unresolvable circular reference? ({})",
        path.join(" -> ")
    )]
    BeanCurrentlyInCreation {
        /// Bean that was requested again.
        name: String,
        /// Creation path that closes the cycle, e.g. `[a, b, a]`.
        path: Vec<String>,
    },
    /// Spring: `org.springframework.beans.factory.BeanCreationException`
    /// (and `UnsatisfiedDependencyException`, which is a subclass).
    #[error("BeanCreationException: Error creating bean with name '{name}': {cause}")]
    BeanCreation {
        /// Bean being created.
        name: String,
        /// Cause.
        #[source]
        cause: Box<BeansError>,
    },
    /// Spring: `org.springframework.beans.factory.support.BeanDefinitionOverrideException`.
    #[error(
        "BeanDefinitionOverrideException: Invalid bean definition with name '{name}': Cannot register bean definition for bean '{name}' since there is already one bound"
    )]
    BeanDefinitionOverride {
        /// Bean name.
        name: String,
    },
    /// Spring: `org.springframework.beans.factory.BeanNotOfRequiredTypeException`.
    #[error(
        "BeanNotOfRequiredTypeException: Bean named '{name}' is expected to be of type '{required}' but was actually of type '{actual}'"
    )]
    BeanNotOfRequiredType {
        /// Bean name.
        name: String,
        /// Requested type.
        required: &'static str,
        /// Actual bean type.
        actual: &'static str,
    },
    /// Spring: `IllegalStateException` raised by the container (unknown scope, closed context, ...).
    #[error("IllegalStateException: {0}")]
    IllegalState(String),
    /// Spring: an exception thrown by user code (factory method, init/destroy callback).
    #[error("{0}")]
    User(BoxError),
}

impl BeansError {
    /// Spring: `NestedExceptionUtils.getMostSpecificCause`.
    pub fn root_cause(&self) -> &BeansError {
        match self {
            BeansError::BeanCreation { cause, .. } => cause.root_cause(),
            other => other,
        }
    }

    /// True for `NoSuchBeanDefinitionException` and its subclass
    /// `NoUniqueBeanDefinitionException` (Java `instanceof` semantics).
    pub fn is_no_such_bean_definition(&self) -> bool {
        matches!(
            self.root_cause(),
            BeansError::NoSuchBeanDefinition { .. } | BeansError::NoUniqueBeanDefinition { .. }
        )
    }

    /// Wraps an error raised while creating `name`, unless it already names `name`.
    pub fn creating(name: &str, cause: BeansError) -> BeansError {
        if let BeansError::BeanCreation { name: n, .. } = &cause {
            if n == name {
                return cause;
            }
        }
        BeansError::BeanCreation {
            name: name.to_string(),
            cause: Box::new(cause),
        }
    }

    /// `NoSuchBeanDefinitionException` for a lookup by name.
    pub fn no_such_name(name: &str) -> BeansError {
        BeansError::NoSuchBeanDefinition {
            name: Some(name.to_string()),
            type_name: None,
            message: format!("No bean named '{name}' available"),
        }
    }

    /// `NoSuchBeanDefinitionException` for a lookup by type.
    pub fn no_such_type(type_name: &'static str, qualifier: Option<&str>) -> BeansError {
        let message = match qualifier {
            Some(q) => format!(
                "No qualifying bean of type '{type_name}' available: expected at least 1 bean which qualifies as autowire candidate. Dependency annotations: {{@Qualifier(\"{q}\")}}"
            ),
            None => format!("No qualifying bean of type '{type_name}' available"),
        };
        BeansError::NoSuchBeanDefinition {
            name: None,
            type_name: Some(type_name),
            message,
        }
    }
}

impl From<BoxError> for BeansError {
    fn from(e: BoxError) -> Self {
        BeansError::User(e)
    }
}
