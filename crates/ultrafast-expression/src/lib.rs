//! Replaces Spring Framework's `spring-expression` module.
//!
//! SpEL, the Spring Expression Language: parser, evaluation context, property and method
//! access, operators, collection selection/projection and templated expressions.
//!
//! Differences from Spring, by design:
//! - No reflection. Values are [`Value`]s; user objects implement [`SpelObject`] (explicit
//!   property/method tables), functions are registered as [`Function`]s with declared
//!   parameter types, and `T(..)` / `new ..` only see types in the [`TypeRegistry`].
//! - No bytecode compiler (`SpelCompilerMode`); instead literal-only expressions are folded to
//!   a constant at parse time ([`SpelExpression::is_constant_folded`]).
//! - `@beanName` goes through the [`BeanResolver`] trait; [`BeanFactoryResolver`] adapts an
//!   `ultrafast_context::ApplicationContext` (feature `context`).
//!
//! ```
//! use ultrafast_expression::{EvaluationContext, SpelExpressionParser, Value};
//!
//! let parser = SpelExpressionParser::new();
//! let ctx = EvaluationContext::standard();
//! ctx.set_variable("n", 20);
//! let v = parser.parse_expression("{1,2,3}.![#this * #n]").unwrap().get_value_in(&ctx).unwrap();
//! assert_eq!(v.to_string(), "[20, 40, 60]");
//! ```

#![warn(missing_docs)]

pub mod ast;
#[cfg(feature = "context")]
mod bean;
mod builtins;
mod context;
pub mod convert;
mod decimal;
mod error;
mod eval;
mod expression;
mod parser;
mod tokenizer;
mod value;

#[cfg(feature = "context")]
pub use bean::{BeanConverter, BeanFactoryResolver};
pub use builtins::{MapEntry, StringBuilder};
pub use context::{
    BeanResolver, ConstructorFn, EvaluationContext, Function, FunctionBody, MapAccessor,
    ParserConfiguration, PropertyAccessor, StandardEvaluationContext, StandardTypeConverter,
    StaticFieldFn, StaticMethodFn, TypeConverter, TypeEntry, TypeRegistry,
};
pub use decimal::BigDecimal;
pub use error::{ExceptionKind, ExpressionException, Insert, SpelMessage, SpelResult};
pub use expression::{
    CompositeStringExpression, Expression, LiteralExpression, ParserContext, SpelExpression,
    SpelExpressionParser,
};
pub use parser::MAX_NESTING_DEPTH;
pub use tokenizer::{Token, TokenKind, Tokenizer};
pub use value::{
    Array, JavaType, List, ListKind, Map, MapKind, SpelObject, TypeKind, Value, java_double,
    java_float,
};

/// Parses `expression` (fuzzing / quick-check entry point; never panics).
pub fn parse(expression: &str) -> SpelResult<SpelExpression> {
    SpelExpressionParser::new().parse_raw(expression)
}
