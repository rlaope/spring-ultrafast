//! `@beanName` resolution against an `ultrafast_context::ApplicationContext`.
//!
//! Spring: `org.springframework.context.expression.BeanFactoryResolver`.

use std::sync::Arc;

use ultrafast_context::ApplicationContext;

use crate::context::{BeanResolver, EvaluationContext};
use crate::value::Value;

/// Turns a bean instance into an expression [`Value`].
pub type BeanConverter = Arc<dyn Fn(&ApplicationContext, &str) -> Option<Value> + Send + Sync>;

/// Spring: `BeanFactoryResolver` — resolves `@name` through `ApplicationContext::get_bean_*`.
///
/// Beans are plain Rust types, so the resolver needs to know how to expose each one to SpEL.
/// Register exposers with [`BeanFactoryResolver::expose`]; a bean that exists but has no
/// matching exposer resolves to an error naming the Spring exception.
#[derive(Clone)]
pub struct BeanFactoryResolver {
    context: ApplicationContext,
    converters: Vec<BeanConverter>,
}

impl BeanFactoryResolver {
    /// Spring: `new BeanFactoryResolver(beanFactory)`.
    pub fn new(context: ApplicationContext) -> Self {
        BeanFactoryResolver {
            context,
            converters: Vec::new(),
        }
    }

    /// Exposes beans of type `T` (looked up by name) through `f`.
    pub fn expose<T, F>(mut self, f: F) -> Self
    where
        T: ?Sized + Send + Sync + 'static,
        F: Fn(Arc<T>) -> Value + Send + Sync + 'static,
    {
        self.converters.push(Arc::new(move |ctx, name| {
            ctx.get_bean_named::<T>(name).ok().map(&f)
        }));
        self
    }

    /// Installs this resolver into `ctx` (Spring: `context.setBeanResolver(..)`).
    pub fn install(self, ctx: &EvaluationContext) {
        ctx.set_bean_resolver(Arc::new(self));
    }
}

impl BeanResolver for BeanFactoryResolver {
    fn resolve(&self, _ctx: &EvaluationContext, bean_name: &str) -> Result<Value, String> {
        let name = bean_name.strip_prefix('&').unwrap_or(bean_name);
        if !self.context.contains_bean(name) {
            return Err(format!(
                "NoSuchBeanDefinitionException: No bean named '{name}' available"
            ));
        }
        for c in &self.converters {
            if let Some(v) = c(&self.context, name) {
                return Ok(v);
            }
        }
        Err(format!(
            "BeanNotOfRequiredTypeException: bean '{name}' has no SpEL exposer registered"
        ))
    }
}
