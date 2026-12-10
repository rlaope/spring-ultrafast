//! Replaces Spring Framework's `spring-aop` module.
//!
//! Aspect-oriented programming woven at compile time, with no proxy objects and no
//! interceptor chain on the call path:
//!
//! - `#[aspect]` on a struct makes it a singleton aspect (AspectJ `aspectOf()`; the struct
//!   must implement `Default`). `#[aspect]` on its `impl` block declares advice:
//!   `#[before("pc")]`, `#[after_returning("pc")]`, `#[after_throwing("pc")]`,
//!   `#[after("pc")]` (finally) and `#[around("pc")]`, plus named pointcuts
//!   `#[pointcut("expr")] fn name() {}`. `#[aspect(order = n)]` on the struct sets
//!   precedence (Spring `@Order`; lower runs outermost).
//! - `#[tag(name)]` declares a custom annotation for `@annotation(name)` / `@within(name)`
//!   pointcuts (Spring: a user-defined `@interface`); built-in attributes such as
//!   `#[transactional]` match by name too.
//! - `#[advised]` on an `impl` block (or a free `fn`) marks join points. At compile time
//!   the macro reads the crate's aspects, evaluates every pointcut against every method
//!   signature ([`pointcut`]), and rewrites the matching method bodies with the advice
//!   inlined. Methods no pointcut matches are left untouched.
//!
//! Advice signatures (`&self` is the aspect):
//!
//! | kind | signature |
//! |---|---|
//! | before | `fn(&self, jp: &JoinPoint)` |
//! | after_returning | `fn(&self, jp: &JoinPoint)` |
//! | after_throwing | `fn(&self, jp: &JoinPoint, err: &dyn Debug)`; runs when a `Result` method returns `Err` |
//! | after | `fn(&self, jp: &JoinPoint)`; runs on return, `Err` and panic |
//! | around (sync methods) | `fn around<P: Proceed>(&self, pjp: P) -> P::Output` |
//! | around (async methods) | `async fn around<P: AsyncProceed>(&self, pjp: P) -> P::Output` |
//!
//! A sync around advice applies to sync methods, an async one to async methods.
//!
//! Differences from Spring AOP (proxy based):
//! - Self-invocation is advised: `self.other()` inside an advised method runs the advice
//!   of `other`, because the advice lives in the method body, not in a proxy.
//! - Only methods inside `#[advised]` items are join points (AspectJ compile-time weaving
//!   of the marked code), and only aspects declared in the same crate are woven.
//! - `this(T)` and `target(T)` both mean the declaring type; `args(..)` matches declared
//!   parameter types at compile time (no runtime type checks, no argument binding).

use std::future::Future;

pub use pointcut::{MethodSignature, Pointcut, PointcutError};
pub use ultrafast_aop_macros::{advised, aspect, tag};
pub use ultrafast_pointcut as pointcut;

/// Spring/AspectJ: the static part of a join point (`JoinPoint.StaticPart`). One `static`
/// per advised method; advice receives `&JoinPoint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinPoint {
    /// Always `"method-execution"` (Spring AOP supports only execution join points).
    pub kind: &'static str,
    /// `module_path!()` of the advised item.
    pub module_path: &'static str,
    /// Declaring type (`""` for a free function).
    pub declaring_type: &'static str,
    /// Method name.
    pub method: &'static str,
    /// Signature as written, e.g. `fn place(&self, id: u64) -> Result<(), E>`.
    pub signature: &'static str,
    /// Whether the method is `async`.
    pub is_async: bool,
}

impl JoinPoint {
    /// Spring: `getSignature().toShortString()`, e.g. `OrderService.place(..)`.
    pub fn short_string(&self) -> String {
        if self.declaring_type.is_empty() {
            format!("{}(..)", self.method)
        } else {
            format!("{}.{}(..)", self.declaring_type, self.method)
        }
    }

    /// Spring: `getSignature().toLongString()`.
    pub fn long_string(&self) -> String {
        format!("{}::{}", self.module_path, self.signature)
    }
}

impl std::fmt::Display for JoinPoint {
    /// Spring: `JoinPoint#toString()` = `execution(<short signature>)`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "execution({})", self.short_string())
    }
}

/// A singleton aspect (AspectJ: `Aspects.aspectOf(Class)`). Implemented by `#[aspect]`.
pub trait Aspect: Send + Sync + 'static {
    /// The aspect instance.
    fn aspect_of() -> &'static Self;
}

/// Spring/AspectJ: `ProceedingJoinPoint` for a synchronous method.
pub trait Proceed {
    /// The advised method's return type.
    type Output;
    /// The join point.
    fn join_point(&self) -> &JoinPoint;
    /// Runs the rest of the chain (inner advice, then the method body).
    fn proceed(self) -> Self::Output;
}

/// `ProceedingJoinPoint` for an `async` method.
pub trait AsyncProceed {
    /// The advised method's return type.
    type Output;
    /// The join point.
    fn join_point(&self) -> &JoinPoint;
    /// Runs the rest of the chain.
    fn proceed(self) -> impl Future<Output = Self::Output>;
}

/// The concrete [`Proceed`] handed to sync around advice.
pub struct ProceedingJoinPoint<'a, F> {
    jp: &'a JoinPoint,
    f: F,
}

impl<'a, F> ProceedingJoinPoint<'a, F> {
    /// Wraps the rest of the chain.
    pub fn new(jp: &'a JoinPoint, f: F) -> Self {
        ProceedingJoinPoint { jp, f }
    }
}

impl<R, F: FnOnce() -> R> Proceed for ProceedingJoinPoint<'_, F> {
    type Output = R;
    fn join_point(&self) -> &JoinPoint {
        self.jp
    }
    #[inline(always)]
    fn proceed(self) -> R {
        (self.f)()
    }
}

/// The concrete [`AsyncProceed`] handed to async around advice.
pub struct AsyncProceedingJoinPoint<'a, F> {
    jp: &'a JoinPoint,
    f: F,
}

impl<'a, F> AsyncProceedingJoinPoint<'a, F> {
    /// Wraps the rest of the chain.
    pub fn new(jp: &'a JoinPoint, f: F) -> Self {
        AsyncProceedingJoinPoint { jp, f }
    }
}

impl<R, Fut: Future<Output = R>, F: FnOnce() -> Fut> AsyncProceed
    for AsyncProceedingJoinPoint<'_, F>
{
    type Output = R;
    fn join_point(&self) -> &JoinPoint {
        self.jp
    }
    #[inline(always)]
    fn proceed(self) -> impl Future<Output = R> {
        (self.f)()
    }
}

/// Items used by the generated code. Not public API.
#[doc(hidden)]
pub mod __private {
    pub use crate::{Aspect, AsyncProceedingJoinPoint, JoinPoint, ProceedingJoinPoint};
    pub use std::sync::OnceLock;

    /// Runs `f` on drop (`after` advice: also on panic and cancellation).
    pub struct Finally<F: FnMut()>(pub F);

    impl<F: FnMut()> Drop for Finally<F> {
        fn drop(&mut self) {
            (self.0)()
        }
    }

    /// Autoref probe: `(&&Probe(&ret)).err()` is `Some(&dyn Debug)` for an `Err` of a
    /// `Result<T, E: Debug>`, `None` otherwise.
    pub struct Probe<'a, T>(pub &'a T);

    /// `Result` returns.
    pub trait ProbeResult<'a> {
        /// The error, if any.
        fn err(self) -> Option<&'a dyn std::fmt::Debug>;
    }
    impl<'a, T, E: std::fmt::Debug> ProbeResult<'a> for &&Probe<'a, Result<T, E>> {
        fn err(self) -> Option<&'a dyn std::fmt::Debug> {
            self.0.as_ref().err().map(|e| e as &dyn std::fmt::Debug)
        }
    }

    /// Any other return type.
    pub trait ProbePlain<'a> {
        /// Always `None`.
        fn err(self) -> Option<&'a dyn std::fmt::Debug>;
    }
    impl<'a, T> ProbePlain<'a> for &Probe<'a, T> {
        fn err(self) -> Option<&'a dyn std::fmt::Debug> {
            None
        }
    }
}
