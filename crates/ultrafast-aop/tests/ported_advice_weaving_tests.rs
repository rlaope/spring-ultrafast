#![allow(non_snake_case)]
//! Ports of Spring advice-semantics tests (spring-aop) onto compile-time weaving: the
//! aspects below are woven into the `#[advised]` items of this test crate.
//!
//! Classes: `AbstractAspectJAdvisorFactoryTests` (singleton-aspect cases), `AspectProxyFactoryTests`
//! (`withSimpleAspect`, `proxiedVarargsWithEnumArray`, `unproxiedVarargsWithEnumArray`),
//! `AspectJExpressionPointcutTests#simpleAdvice`, `AspectJPrecedenceComparatorTests`
//! (observed as advice nesting), `MethodInvocationProceedingJoinPointTests` (the static
//! join point handed to advice), `AbstractProxyExceptionHandlingTests` (errors seen by advice
//! and caller), `NameMatchMethodPointcutTests` (name-pattern advice counting) and
//! `CglibAopProxyKotlinTests` (call-through without advice).
//!
//! Each Spring fixture type lives in its own module, under its own name (the weaver keys an
//! `#[advised]` impl by file and type name), so that only the aspect written for it matches. Aspects are process-wide singletons; tests that share one hold
//! `TEST_LOCK` and reset its counters first.

use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use ultrafast_aop::{AsyncProceed, JoinPoint, Proceed, aspect};

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Serializes tests that read `LOG` or shared aspect counters (sync tests only).
fn lock() -> tokio::sync::MutexGuard<'static, ()> {
    TEST_LOCK.blocking_lock()
}

fn log(s: impl Into<String>) {
    LOG.lock().unwrap().push(s.into());
}

fn take() -> Vec<String> {
    std::mem::take(&mut *LOG.lock().unwrap())
}

// ============================================================================ aspects

/// `AbstractAspectJAdvisorFactoryTests.NamedPointcutAspectWithoutFQN`: a named pointcut in
/// the aspect, around advice returning -1 without proceeding.
#[aspect]
#[derive(Default)]
pub struct NamedPointcutAspect;

#[aspect]
impl NamedPointcutAspect {
    #[pointcut("execution(* named::*.getAge())")]
    fn get_age() {}

    #[around("get_age()")]
    fn change_return_value<P: Proceed>(&self, _pjp: P) -> i32 {
        -1
    }
}

/// `CommonPointcuts`: a pointcut library aspect without advice
/// (`NamedPointcutAspectWithFQN` refers to it from another aspect).
#[aspect]
#[derive(Default)]
pub struct CommonPointcuts;

#[aspect]
impl CommonPointcuts {
    #[pointcut("execution(* named_fqn::*.getAge())")]
    fn common_get_age() {}

    #[pointcut("execution(i32 library::*.get*())")]
    fn property_access() {}
}

/// `NamedPointcutAspectWithFQN` / `NamedPointcutAspectFromLibrary`: advice on a pointcut
/// declared by another aspect.
#[aspect]
#[derive(Default)]
pub struct NamedPointcutFromLibraryAspect;

#[aspect]
impl NamedPointcutFromLibraryAspect {
    #[around("common_get_age()")]
    fn change_return_value<P: Proceed>(&self, _pjp: P) -> i32 {
        -1
    }

    #[around("property_access()")]
    fn change_return_type<P: Proceed>(&self, _pjp: P) -> i32 {
        -1
    }
}

/// `ExceptionThrowingAspect`: before advice that throws (a panic here; the Rust
/// analogue of an unchecked exception).
#[aspect]
#[derive(Default)]
pub struct ExceptionThrowingAspect;

#[aspect]
impl ExceptionThrowingAspect {
    #[before("execution(* throwing::*.getAge())")]
    fn throw_exception(&self, _jp: &JoinPoint) {
        panic!("UnsupportedOperationException");
    }
}

/// `TwoAdviceAspect` (spring-aop test fixture): around on `age()` returns the number of
/// `setAge(int)` calls counted by before advice.
#[aspect]
#[derive(Default)]
pub struct TwoAdviceAspect {
    total_calls: AtomicI32,
}

#[aspect]
impl TwoAdviceAspect {
    #[around("execution(* two_advice::*.age())")]
    fn return_call_count<P: Proceed>(&self, _pjp: P) -> i32 {
        self.total_calls.load(Ordering::SeqCst)
    }

    #[before("execution(* two_advice::*.setAge(i32))")]
    fn count_set(&self, _jp: &JoinPoint) {
        self.total_calls.fetch_add(1, Ordering::SeqCst);
    }
}

/// `InvocationTrackingAspect`: one advice of each kind on `echo(*)`.
#[aspect]
#[derive(Default)]
pub struct InvocationTrackingAspect;

#[aspect]
impl InvocationTrackingAspect {
    #[pointcut("execution(* tracking::Echo.echo(*))")]
    fn echo() {}

    #[around("echo()")]
    fn around<P: Proceed>(&self, pjp: P) -> P::Output {
        log("around - start");
        struct End;
        impl Drop for End {
            fn drop(&mut self) {
                log("around - end");
            }
        }
        let _end = End;
        pjp.proceed()
    }

    #[before("echo()")]
    fn before(&self, _jp: &JoinPoint) {
        log("before");
    }

    #[after("echo()")]
    fn after(&self, _jp: &JoinPoint) {
        log("after");
    }

    #[after_returning("this(Echo) && execution(* echo(*))")]
    fn after_returning(&self, _jp: &JoinPoint) {
        log("after returning");
    }

    #[after_throwing("this(Echo) && execution(* echo(*))")]
    fn after_throwing(&self, _jp: &JoinPoint, _e: &dyn std::fmt::Debug) {
        log("after throwing");
    }
}

/// `DoublingAspect` / `IncrementingAspect`: two around advices on `getAge()`; the
/// incrementing one is declared first in the same aspect order slot, so it is outermost
/// in Spring's sorted chain: `(42 + 1) * 2` with doubling outer, here incrementing inner.
#[aspect(order = 10)]
#[derive(Default)]
pub struct DoublingAspect;

#[aspect]
impl DoublingAspect {
    #[around("execution(* incrementing::*.getAge())")]
    fn double_age<P: Proceed<Output = i32>>(&self, pjp: P) -> i32 {
        pjp.proceed() * 2
    }
}

#[aspect(order = 20)]
#[derive(Default)]
pub struct IncrementingAspect;

#[aspect]
impl IncrementingAspect {
    #[around("execution(* incrementing::*.getAge())")]
    fn increment_age<P: Proceed<Output = i32>>(&self, pjp: P) -> i32 {
        pjp.proceed() + 1
    }
}

/// `NoDeclarePrecedenceShouldFail`: before advice that would blow up, shadowed by an
/// around advice of the same aspect that never proceeds (around runs first).
#[aspect]
#[derive(Default)]
pub struct NoDeclarePrecedenceAspect;

#[aspect]
impl NoDeclarePrecedenceAspect {
    #[pointcut("execution(i32 precedence::*.getAge())")]
    fn precedence_get_age() {}

    #[before("precedence_get_age()")]
    fn blow_up_but_doesnt_matter_because_around_advice_wont_let_this_be_invoked(
        &self,
        _jp: &JoinPoint,
    ) {
        panic!("IllegalStateException");
    }

    #[around("precedence_get_age()")]
    fn prevent_execution<P: Proceed>(&self, _pjp: P) -> i32 {
        42
    }
}

/// `MultiplyReturnValue` (AspectProxyFactoryTests): around advice doubling `int getAge()`.
#[aspect]
#[derive(Default)]
pub struct MultiplyReturnValue {
    invocations: AtomicUsize,
}

#[aspect]
impl MultiplyReturnValue {
    #[around("execution(i32 multiply::*.getAge())")]
    fn double_return_value<P: Proceed<Output = i32>>(&self, pjp: P) -> i32 {
        self.invocations.fetch_add(1, Ordering::SeqCst);
        pjp.proceed() * 2
    }
}

/// `LoggingAspectOnVarargs` / `LoggingAspectOnSetter`.
#[aspect]
#[derive(Default)]
pub struct LoggingAspects {
    varargs: AtomicUsize,
    setters: AtomicUsize,
}

#[aspect]
impl LoggingAspects {
    #[around("execution(* varargs::VarargsBean.doWithVarargs(*))")]
    fn log_varargs<P: Proceed>(&self, pjp: P) -> P::Output {
        self.varargs.fetch_add(1, Ordering::SeqCst);
        pjp.proceed()
    }

    #[around("execution(* varargs::SetterLoggedBean.setAge(*))")]
    fn log_setter<P: Proceed>(&self, pjp: P) -> P::Output {
        self.setters.fetch_add(1, Ordering::SeqCst);
        pjp.proceed()
    }
}

/// `CallCountingInterceptor` (AspectJExpressionPointcutTests#simpleAdvice).
#[aspect]
#[derive(Default)]
pub struct CallCountingAspect {
    count: AtomicUsize,
}

#[aspect]
impl CallCountingAspect {
    #[around("execution(int simple::SimpleTestBean.getAge())")]
    fn count<P: Proceed>(&self, pjp: P) -> P::Output {
        self.count.fetch_add(1, Ordering::SeqCst);
        pjp.proceed()
    }
}

/// `SerializableNopInterceptor` over a `NameMatchMethodPointcut` mapped to `echo`, `set*`.
#[aspect]
#[derive(Default)]
pub struct NopInterceptor {
    count: AtomicUsize,
}

#[aspect]
impl NopInterceptor {
    #[before(
        "execution(* name_match::Person.echo(..)) || execution(* name_match::Person.set*(..))"
    )]
    fn nop(&self, _jp: &JoinPoint) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

/// `AbstractProxyExceptionHandlingTests.captureThrowable()`: sees what the target threw.
#[aspect]
#[derive(Default)]
pub struct CaptureThrowable;

#[aspect]
impl CaptureThrowable {
    #[after_throwing("execution(* exceptions::MyClass.*(..))")]
    fn capture(&self, _jp: &JoinPoint, err: &dyn std::fmt::Debug) {
        log(format!("seen:{err:?}"));
    }
}

/// `MethodInvocationProceedingJoinPointTests`: records the static join point.
#[aspect]
#[derive(Default)]
pub struct JoinPointRecorder {
    seen: Mutex<Vec<JoinPoint>>,
}

#[aspect]
impl JoinPointRecorder {
    #[before("execution(* join_point::JpTestBean.*(..))")]
    fn record(&self, jp: &JoinPoint) {
        self.seen.lock().unwrap().push(*jp);
    }

    #[around("execution(* join_point::JpTestBean.*(..))")]
    fn record_around<P: Proceed>(&self, pjp: P) -> P::Output {
        log(format!("around:{}", pjp.join_point()));
        pjp.proceed()
    }
}

/// Suspending-function interception (`JdkDynamicAopProxyKotlinTests`): async around advice
/// that replaces or passes through the value of an `async fn`.
#[aspect]
#[derive(Default)]
pub struct SuspendAspect;

#[aspect]
impl SuspendAspect {
    #[around("execution(* suspending::TestBeanImpl.*(..))")]
    async fn intercept<P: AsyncProceed>(&self, pjp: P) -> P::Output {
        log(format!("suspend:{}", pjp.join_point().method));
        pjp.proceed().await
    }

    #[around("execution(* suspending::ReplacingBean.returnString(..))")]
    async fn replace<P: AsyncProceed>(&self, _pjp: P) -> String {
        "bar".to_string()
    }
}

/// `MethodInterceptor { <replacement> }` of each `proxiedSuspendedInvocation*` test: async
/// around advice that returns its own value without proceeding.
#[aspect]
#[derive(Default)]
pub struct ValueReplacingAspect;

#[aspect]
impl ValueReplacingAspect {
    #[around("execution(* *values::*ValueBean.returnValueClass(..))")]
    async fn value_class<P: AsyncProceed>(&self, _p: P) -> values::ValueClass {
        values::ValueClass("bar".into())
    }
    #[around("execution(* *values::*ValueBean.returnNullableValueClass(..))")]
    async fn nullable_value_class<P: AsyncProceed>(&self, _p: P) -> Option<values::ValueClass> {
        Some(values::ValueClass("bar".into()))
    }
    #[around("execution(* *values::*ValueBean.returnNullableValueClassNull(..))")]
    async fn nullable_value_class_null<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::ValueClass> {
        None
    }
    #[around("execution(* *values::*ValueBean.returnValueClassNullableValue(..))")]
    async fn vc_nullable_value<P: AsyncProceed>(&self, _p: P) -> values::ValueClassNullableValue {
        values::ValueClassNullableValue(Some("bar".into()))
    }
    #[around("execution(* *values::*ValueBean.returnValueClassNullableValueNull(..))")]
    async fn vc_nullable_value_null<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> values::ValueClassNullableValue {
        values::ValueClassNullableValue(None)
    }
    #[around("execution(* *values::*ValueBean.returnResult(..))")]
    async fn result<P: AsyncProceed>(&self, _p: P) -> Result<String, String> {
        Ok("bar".into())
    }
    #[around("execution(* *values::*ValueBean.returnAny(..))")]
    async fn any<P: AsyncProceed>(&self, _p: P) -> Box<dyn std::any::Any + Send> {
        Box::new(values::ValueClass("bar".into()))
    }
    #[around("execution(* *values::*ValueBean.returnValueClassPrimitiveValue(..))")]
    async fn primitive<P: AsyncProceed>(&self, _p: P) -> values::ValueClassPrimitiveValue {
        values::ValueClassPrimitiveValue(1)
    }
    #[around("execution(* *values::*ValueBean.returnNullableValueClassPrimitiveValue(..))")]
    async fn nullable_primitive<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::ValueClassPrimitiveValue> {
        Some(values::ValueClassPrimitiveValue(1))
    }
    #[around("execution(* *values::*ValueBean.returnNullableValueClassPrimitiveValueNull(..))")]
    async fn nullable_primitive_null<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::ValueClassPrimitiveValue> {
        None
    }
    #[around("execution(* *values::*ValueBean.returnNullableValueClassNullableValue(..))")]
    async fn nullable_nullable<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::ValueClassNullableValue> {
        Some(values::ValueClassNullableValue(Some("bar".into())))
    }
    #[around("execution(* *values::*ValueBean.returnNullableValueClassNullableValueNull(..))")]
    async fn nullable_nullable_null<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::ValueClassNullableValue> {
        Some(values::ValueClassNullableValue(None))
    }
    #[around("execution(* *values::*ValueBean.returnNullableGenericValueClass(..))")]
    async fn nullable_generic<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::GenericValueClass<String>> {
        Some(values::GenericValueClass("bar".to_string()))
    }
    #[around("execution(* *values::*ValueBean.returnNestedValueClass(..))")]
    async fn nested<P: AsyncProceed>(&self, _p: P) -> values::NestedValueClass {
        values::NestedValueClass(values::ValueClass("bar".into()))
    }
    #[around("execution(* *values::*ValueBean.returnNullableNestedValueClassPrimitiveValue(..))")]
    async fn nullable_nested_primitive<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::NestedValueClassPrimitiveValue> {
        Some(values::NestedValueClassPrimitiveValue(
            values::ValueClassPrimitiveValue(1),
        ))
    }
    #[around("execution(* *values::*ValueBean.returnNullableNestedValueClassNullableValue(..))")]
    async fn nullable_nested_nullable<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::NestedValueClassNullableValue> {
        Some(values::NestedValueClassNullableValue(
            values::ValueClassNullableValue(Some("bar".into())),
        ))
    }
    #[around("execution(* *values::*ValueBean.returnNullableNonNullGenericValueClass(..))")]
    async fn nullable_non_null_generic<P: AsyncProceed>(
        &self,
        _p: P,
    ) -> Option<values::NonNullGenericValueClass<String>> {
        Some(values::NonNullGenericValueClass("bar".to_string()))
    }
    #[around("execution(* *values::*ValueBean.returnNullableResult(..))")]
    async fn nullable_result<P: AsyncProceed>(&self, _p: P) -> Option<Result<String, String>> {
        Some(Ok("bar".into()))
    }
    #[around("execution(* *values::*OverridingValueClassBean.returnValue(..))")]
    async fn overriding_value_class<P: AsyncProceed>(&self, _p: P) -> values::ValueClass {
        values::ValueClass("bar".into())
    }
    #[around("execution(* *values::*OverridingAnyBean.returnValue(..))")]
    async fn overriding_any<P: AsyncProceed>(&self, _p: P) -> Box<dyn std::any::Any + Send> {
        Box::new(values::ValueClass("bar".into()))
    }
    #[around("execution(* cglib_values::OpenReplacingBean.returnString(..))")]
    async fn open_string<P: AsyncProceed>(&self, _p: P) -> String {
        "bar".to_string()
    }
    #[around("execution(* *values::*OverridingGenericBean.returnValue(..))")]
    async fn overriding_generic<P: AsyncProceed>(&self, _p: P) -> values::ValueClass {
        values::ValueClass("bar".into())
    }
    #[around("execution(* cglib_values::OverridingGenericParameterBean.returnValue(String))")]
    async fn overriding_generic_parameter<P: AsyncProceed>(&self, _p: P) -> values::ValueClass {
        values::ValueClass("bar".into())
    }
    #[around(
        "execution(* cglib_values::OverloadingGenericParameterBean.returnValueString(String))"
    )]
    async fn overloading_generic_parameter<P: AsyncProceed>(&self, _p: P) -> values::ValueClass {
        values::ValueClass("bar".into())
    }
    #[around("execution(* *values::*PrivateValueClassBean.returnValue(..))")]
    async fn private_value_class<P: AsyncProceed>(&self, _p: P) -> values::PrivateValueClass {
        values::PrivateValueClass("bar".into())
    }
}

/// Pass-through advice (`MethodInterceptor { it.proceed() }`) for the `*Proceed` cases and
/// for `CglibAopProxyKotlinTests.MyKotlinBean`.
#[aspect]
#[derive(Default)]
pub struct ProceedingAspect {
    calls: AtomicUsize,
    /// Only `MyKotlinBean` (sync) calls: the async `*Proceed` tests run unlocked.
    sync_calls: AtomicUsize,
}

#[aspect]
impl ProceedingAspect {
    #[around("execution(* *values::*ProceedBean.*(..))")]
    async fn proceed_async<P: AsyncProceed>(&self, pjp: P) -> P::Output {
        self.calls.fetch_add(1, Ordering::SeqCst);
        pjp.proceed().await
    }
    #[around("execution(* suspending::MyKotlinBean.*(..))")]
    fn proceed_sync<P: Proceed>(&self, pjp: P) -> P::Output {
        self.sync_calls.fetch_add(1, Ordering::SeqCst);
        pjp.proceed()
    }
}

/// `ThrowsAdviceInterceptorTests.MyThrowsHandler`: counts the errors it sees; on `Boom` its
/// handler itself throws (`handlerMethodThrowsException`).
#[aspect]
#[derive(Default)]
pub struct MyThrowsHandler {
    calls: AtomicUsize,
}

#[aspect]
impl MyThrowsHandler {
    #[after_throwing("execution(* throws_advice::Target.*(..))")]
    fn after_throwing(&self, _jp: &JoinPoint, err: &dyn std::fmt::Debug) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if format!("{err:?}").contains("Remote") {
            panic!("handler Throwable");
        }
    }
}

/// `AspectJPrecedenceComparatorTests#sameAspectNoAfterAdvice`: two before advices of one
/// aspect run in declaration order; around advice of the same aspect runs before both.
#[aspect]
#[derive(Default)]
pub struct SomeAspect;

#[aspect]
impl SomeAspect {
    #[before("execution(* precedence_same::MessageService.getMessage(..))")]
    fn early_before(&self, _jp: &JoinPoint) {
        log("before(early)");
    }
    #[before("execution(* precedence_same::MessageService.getMessage(..))")]
    fn late_before(&self, _jp: &JoinPoint) {
        log("before(late)");
    }
    #[around("execution(* precedence_same::MessageService.getMessage(..))")]
    fn around<P: Proceed>(&self, pjp: P) -> P::Output {
        log("around");
        pjp.proceed()
    }
}

/// `NameMatchMethodPointcutTests#methodNamePatternsMappedAsVarargs`:
/// `setMappedNames("set*", "echo")`.
#[aspect]
#[derive(Default)]
pub struct VarargsNopInterceptor {
    count: AtomicUsize,
}

#[aspect]
impl VarargsNopInterceptor {
    #[before(
        "execution(* name_match_varargs::VarargsPerson.set*(..)) || execution(* name_match_varargs::VarargsPerson.echo(..))"
    )]
    fn nop(&self, _jp: &JoinPoint) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

/// `AspectJPrecedenceComparatorTests`: `HIGH_PRECEDENCE_ADVISOR_ORDER = 100`.
#[aspect(order = 100)]
#[derive(Default)]
pub struct HighPrecedenceAspect;

#[aspect]
impl HighPrecedenceAspect {
    #[after("execution(* prec::Svc.higherAfter(..))")]
    fn after_high(&self, _jp: &JoinPoint) {
        log("after(high)");
    }
    #[around("execution(* prec::Svc.lowerAfter(..))")]
    fn around_high<P: Proceed>(&self, pjp: P) -> P::Output {
        log("around-start(high)");
        let r = pjp.proceed();
        log("around-end(high)");
        r
    }
}

/// `LOW_PRECEDENCE_ADVISOR_ORDER = 200`.
#[aspect(order = 200)]
#[derive(Default)]
pub struct LowPrecedenceAspect;

#[aspect]
impl LowPrecedenceAspect {
    #[around("execution(* prec::Svc.higherAfter(..))")]
    fn around_low<P: Proceed>(&self, pjp: P) -> P::Output {
        log("around-start(low)");
        let r = pjp.proceed();
        log("around-end(low)");
        r
    }
    #[after("execution(* prec::Svc.lowerAfter(..))")]
    fn after_low(&self, _jp: &JoinPoint) {
        log("after(low)");
    }
}

/// `sameAspectAfterAdvice`: after + around advice in one aspect.
#[aspect(order = 300)]
#[derive(Default)]
pub struct SameAspectAfter;

#[aspect]
impl SameAspectAfter {
    #[after("execution(* prec::Svc.sameAspect(..))")]
    fn after(&self, _jp: &JoinPoint) {
        log("after");
    }
    #[around("execution(* prec::Svc.sameAspect(..))")]
    fn around<P: Proceed>(&self, pjp: P) -> P::Output {
        log("around-start");
        let r = pjp.proceed();
        log("around-end");
        r
    }
}

/// `sameAdvisorPrecedenceDifferentAspect*`: two aspects with the same order (400).
#[aspect(order = 400)]
#[derive(Default)]
pub struct SomeAspectSameOrder;

#[aspect]
impl SomeAspectSameOrder {
    #[before("execution(* prec::Svc.differentAspects(..))")]
    fn before(&self, _jp: &JoinPoint) {
        log("someAspect:before");
    }
    #[after("execution(* prec::Svc.differentAspectsAfter(..))")]
    fn after(&self, _jp: &JoinPoint) {
        log("someAspect:after");
    }
}

#[aspect(order = 400)]
#[derive(Default)]
pub struct SomeOtherAspectSameOrder;

#[aspect]
impl SomeOtherAspectSameOrder {
    #[before("execution(* prec::Svc.differentAspects(..))")]
    fn before(&self, _jp: &JoinPoint) {
        log("someOtherAspect:before");
    }
    #[around("execution(* prec::Svc.differentAspectsAfter(..))")]
    fn around<P: Proceed>(&self, pjp: P) -> P::Output {
        log("someOtherAspect:around");
        pjp.proceed()
    }
}

/// `TrickyAspectJPointcutExpressionTests.LogUserAdvice` (before + throws advice).
#[aspect]
#[derive(Default)]
pub struct LogUserAdvice {
    count_before: AtomicUsize,
    count_throws: AtomicUsize,
}

#[aspect]
impl LogUserAdvice {
    #[pointcut("within(tricky::UnconditionalServiceImpl) || @within(log)")]
    fn logged() {}

    #[before("logged()")]
    fn before(&self, _jp: &JoinPoint) {
        self.count_before.fetch_add(1, Ordering::SeqCst);
    }

    #[after_throwing("logged()")]
    fn after_throwing(&self, _jp: &JoinPoint, _ex: &dyn std::fmt::Debug) {
        self.count_throws.fetch_add(1, Ordering::SeqCst);
    }
}

/// `SerializableNopInterceptor` with no mapped names: a pointcut for a type nothing calls.
#[aspect]
#[derive(Default)]
pub struct UnmappedNopInterceptor {
    count: AtomicUsize,
}

#[aspect]
impl UnmappedNopInterceptor {
    #[before("execution(* name_match_none::NoSuchType.*(..))")]
    fn nop(&self, _jp: &JoinPoint) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

// ======================================================================== join points

pub mod named {
    use ultrafast_aop::advised;

    pub struct NamedBean {
        pub age: i32,
    }

    #[advised]
    impl NamedBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            self.age
        }
    }
}

pub mod named_fqn {
    use ultrafast_aop::advised;

    pub struct FqnBean {
        pub age: i32,
    }

    #[advised]
    impl FqnBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            self.age
        }
    }
}

pub mod library {
    use ultrafast_aop::advised;

    pub struct LibraryBean {
        pub age: i32,
        pub name: String,
    }

    #[advised]
    impl LibraryBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            self.age
        }
        /// Not `int`: not a `propertyAccess()` join point.
        #[allow(non_snake_case)]
        pub fn getName(&self) -> String {
            self.name.clone()
        }
    }
}

pub mod throwing {
    use ultrafast_aop::advised;

    pub struct ThrowingBean;

    #[advised]
    impl ThrowingBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            super::log("body:getAge");
            0
        }
    }
}

pub mod two_advice {
    use std::cell::Cell;
    use ultrafast_aop::advised;

    #[derive(Default)]
    pub struct TwoAdviceBean {
        age: Cell<i32>,
        name: std::cell::RefCell<String>,
    }

    #[advised]
    impl TwoAdviceBean {
        pub fn age(&self) -> i32 {
            self.age.get()
        }
        #[allow(non_snake_case)]
        pub fn setAge(&self, age: i32) {
            self.age.set(age)
        }
        #[allow(non_snake_case)]
        pub fn setName(&self, name: &str) {
            *self.name.borrow_mut() = name.to_string();
        }
    }
}

pub mod tracking {
    use ultrafast_aop::advised;

    pub struct Echo;

    #[advised]
    impl Echo {
        pub fn echo(&self, obj: Result<i32, String>) -> Result<i32, String> {
            obj
        }
    }
}

pub mod incrementing {
    use ultrafast_aop::advised;

    pub struct IncrementingBean {
        pub age: i32,
    }

    #[advised]
    impl IncrementingBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            self.age
        }
    }
}

pub mod precedence {
    use ultrafast_aop::advised;

    pub struct PrecedenceBean;

    #[advised]
    impl PrecedenceBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            0
        }
    }
}

pub mod multiply {
    use ultrafast_aop::advised;

    pub struct MultiplyBean {
        pub age: i32,
    }

    #[advised]
    impl MultiplyBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            self.age
        }
    }
}

pub mod varargs {
    use ultrafast_aop::advised;

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum MyEnum {
        A,
        B,
    }

    pub struct VarargsBean;

    #[advised]
    impl VarargsBean {
        /// `boolean doWithVarargs(MyInterface... args)`.
        #[allow(non_snake_case)]
        pub fn doWithVarargs(&self, args: &[MyEnum]) -> bool {
            args.contains(&MyEnum::A) || args.contains(&MyEnum::B)
        }
    }

    pub struct SetterLoggedBean;

    #[advised]
    impl SetterLoggedBean {
        #[allow(non_snake_case)]
        pub fn doWithVarargs(&self, args: &[MyEnum]) -> bool {
            !args.is_empty()
        }
        #[allow(non_snake_case)]
        pub fn setAge(&self, _age: i32) {}
    }
}

pub mod simple {
    use std::cell::Cell;
    use ultrafast_aop::advised;

    #[derive(Default)]
    pub struct SimpleTestBean {
        age: Cell<i32>,
    }

    #[advised]
    impl SimpleTestBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> int {
            self.age.get()
        }
        #[allow(non_snake_case)]
        pub fn setAge(&self, age: i32) {
            self.age.set(age)
        }
    }

    /// Java `int`, so the Spring expression `execution(int ..getAge())` reads unchanged.
    #[allow(non_camel_case_types)]
    pub type int = i32;
}

pub mod name_match {
    use std::cell::{Cell, RefCell};
    use ultrafast_aop::advised;

    #[derive(Default)]
    pub struct Person {
        name: RefCell<String>,
        age: Cell<i32>,
    }

    #[advised]
    impl Person {
        #[allow(non_snake_case)]
        pub fn getName(&self) -> String {
            self.name.borrow().clone()
        }
        #[allow(non_snake_case)]
        pub fn setName(&self, name: &str) {
            *self.name.borrow_mut() = name.to_string();
        }
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            self.age.get()
        }
        #[allow(non_snake_case)]
        pub fn setAge(&self, age: i32) {
            self.age.set(age)
        }
        pub fn echo(&self, o: Option<String>) -> Option<String> {
            o
        }
    }
}

pub mod exceptions {
    use ultrafast_aop::advised;

    #[derive(Debug, PartialEq)]
    pub enum Thrown {
        DeclaredChecked,
    }

    pub struct MyClass;

    #[advised]
    impl MyClass {
        /// `void doSomething() throws DeclaredCheckedException`.
        #[allow(non_snake_case)]
        pub fn doSomething(&self, fail: bool) -> Result<(), Thrown> {
            if fail {
                Err(Thrown::DeclaredChecked)
            } else {
                Ok(())
            }
        }
        /// An unchecked exception: a panic.
        #[allow(non_snake_case)]
        pub fn doSomethingUnchecked(&self) {
            panic!("RuntimeException")
        }
    }
}

pub mod join_point {
    use ultrafast_aop::advised;

    pub struct JpTestBean {
        pub age: i32,
    }

    #[advised]
    impl JpTestBean {
        #[allow(non_snake_case)]
        pub fn getAge(&self) -> i32 {
            self.age
        }
        #[allow(non_snake_case)]
        pub fn setName(&self, _name: &str) {}
        #[allow(non_snake_case)]
        pub async fn getSpouse(&self) -> Option<String> {
            None
        }
    }
}

pub mod suspending {
    use ultrafast_aop::advised;

    #[derive(Debug, Clone, PartialEq)]
    pub struct ValueClass(pub String);

    pub struct TestBeanImpl;

    #[advised]
    impl TestBeanImpl {
        #[allow(non_snake_case)]
        pub async fn returnValueClass(&self) -> ValueClass {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            ValueClass("foo".into())
        }
        #[allow(non_snake_case)]
        pub async fn returnNullableValueClass(&self) -> Option<ValueClass> {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            None
        }
        #[allow(non_snake_case)]
        pub async fn returnResult(&self) -> Result<String, String> {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            Ok("foo".into())
        }
    }

    pub struct ReplacingBean;

    #[advised]
    impl ReplacingBean {
        #[allow(non_snake_case)]
        pub async fn returnString(&self) -> String {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            "foo".into()
        }
    }

    pub struct MyKotlinBean;

    #[advised]
    impl MyKotlinBean {
        pub fn capitalize(&self, value: &str) -> String {
            value.to_uppercase()
        }
        #[allow(non_snake_case)]
        pub fn uncheckedException(&self) {
            panic!("IllegalStateException")
        }
        #[allow(non_snake_case)]
        pub fn checkedException(&self) -> Result<(), CheckedException> {
            Err(CheckedException)
        }
    }

    #[derive(Debug, PartialEq)]
    pub struct CheckedException;
}

pub mod prec {
    use ultrafast_aop::advised;

    pub struct Svc;

    #[advised]
    #[allow(non_snake_case)]
    impl Svc {
        pub fn higherAfter(&self) -> &'static str {
            super::log("body");
            "test"
        }
        pub fn lowerAfter(&self) -> &'static str {
            super::log("body");
            "test"
        }
        pub fn sameAspect(&self) -> &'static str {
            super::log("body");
            "test"
        }
        pub fn differentAspects(&self) -> &'static str {
            super::log("body");
            "test"
        }
        pub fn differentAspectsAfter(&self) -> &'static str {
            super::log("body");
            "test"
        }
    }
}

pub mod exceptions_plain {
    use ultrafast_aop::advised;

    #[derive(Debug, PartialEq)]
    pub struct DeclaredCheckedException;

    /// The same `MyClass` contract with no interceptor applied.
    pub struct PlainClass;

    #[advised]
    impl PlainClass {
        #[allow(non_snake_case)]
        pub fn doSomething(&self) -> Result<(), DeclaredCheckedException> {
            Err(DeclaredCheckedException)
        }
        #[allow(non_snake_case)]
        pub fn doSomethingUnchecked(&self) {
            panic!("RuntimeException")
        }
    }
}

pub mod tricky {
    use ultrafast_aop::{advised, tag};

    #[derive(Debug, PartialEq)]
    pub struct TestException(pub String);

    pub trait TestService {
        fn say_hello(&self) -> Result<String, TestException>;
    }

    /// Advised by an unconditional pointcut (every method of this target).
    pub struct UnconditionalServiceImpl;

    #[advised]
    impl TestService for UnconditionalServiceImpl {
        fn say_hello(&self) -> Result<String, TestException> {
            Err(TestException("TestServiceImpl".into()))
        }
    }

    /// `@Log public static class TestServiceImpl`.
    #[tag(log)]
    pub struct TestServiceImpl;

    #[advised]
    impl TestService for TestServiceImpl {
        fn say_hello(&self) -> Result<String, TestException> {
            Err(TestException("TestServiceImpl".into()))
        }
    }
}

pub mod name_match_none {
    use ultrafast_aop::advised;

    #[derive(Default)]
    pub struct PlainPerson;

    #[advised]
    impl PlainPerson {
        #[allow(non_snake_case)]
        pub fn getName(&self) -> String {
            String::new()
        }
        #[allow(non_snake_case)]
        pub fn setName(&self, _name: &str) {}
        pub fn echo(&self, o: Option<String>) -> Option<String> {
            o
        }
    }
}

pub mod throws_advice {
    use ultrafast_aop::advised;

    #[derive(Debug, PartialEq)]
    pub enum Failure {
        /// `ConnectException` (a `RemoteException`).
        RemoteConnect,
    }

    pub struct Target;

    #[advised]
    impl Target {
        pub fn call(&self, fail: Option<Failure>) -> Result<i32, Failure> {
            match fail {
                Some(f) => Err(f),
                None => Ok(7),
            }
        }
    }
}

pub mod precedence_same {
    use ultrafast_aop::advised;

    pub struct MessageService;

    #[advised]
    impl MessageService {
        #[allow(non_snake_case)]
        pub fn getMessage(&self) -> &'static str {
            "test"
        }
    }
}

pub mod name_match_varargs {
    use std::cell::RefCell;
    use ultrafast_aop::advised;

    #[derive(Default)]
    pub struct VarargsPerson {
        name: RefCell<String>,
    }

    #[advised]
    impl VarargsPerson {
        #[allow(non_snake_case)]
        pub fn getName(&self) -> String {
            self.name.borrow().clone()
        }
        #[allow(non_snake_case)]
        pub fn setName(&self, name: &str) {
            *self.name.borrow_mut() = name.to_string();
        }
        pub fn echo(&self, o: Option<String>) -> Option<String> {
            o
        }
    }
}

/// `JdkDynamicAopProxyKotlinTests` fixtures: Kotlin value classes are Rust newtypes,
/// `T?` is `Option<T>`, Kotlin `Result<T>` is `Result<T, String>`, `Any` is a boxed `Any`.
#[allow(non_snake_case)]
pub mod values {
    use std::time::Duration;
    use ultrafast_aop::advised;

    #[derive(Debug, Clone, PartialEq)]
    pub struct ValueClass(pub String);
    #[derive(Debug, Clone, PartialEq)]
    pub struct ValueClassNullableValue(pub Option<String>);
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct ValueClassPrimitiveValue(pub i32);
    #[derive(Debug, Clone, PartialEq)]
    pub struct GenericValueClass<T>(pub T);
    #[derive(Debug, Clone, PartialEq)]
    pub struct NestedValueClass(pub ValueClass);
    #[derive(Debug, Clone, PartialEq)]
    pub struct NestedValueClassPrimitiveValue(pub ValueClassPrimitiveValue);
    #[derive(Debug, Clone, PartialEq)]
    pub struct NestedValueClassNullableValue(pub ValueClassNullableValue);
    #[derive(Debug, Clone, PartialEq)]
    pub struct NonNullGenericValueClass<T>(pub T);

    async fn delay() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    /// `TestBeanImpl`: what the target would return if the advice proceeded.
    pub struct ValueBean;

    #[advised]
    impl ValueBean {
        pub async fn returnValueClass(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
        pub async fn returnNullableValueClass(&self) -> Option<ValueClass> {
            delay().await;
            None
        }
        pub async fn returnNullableValueClassNull(&self) -> Option<ValueClass> {
            delay().await;
            Some(ValueClass("foo".into()))
        }
        pub async fn returnValueClassNullableValue(&self) -> ValueClassNullableValue {
            delay().await;
            ValueClassNullableValue(None)
        }
        pub async fn returnValueClassNullableValueNull(&self) -> ValueClassNullableValue {
            delay().await;
            ValueClassNullableValue(Some("foo".into()))
        }
        pub async fn returnResult(&self) -> Result<String, String> {
            delay().await;
            Ok("foo".into())
        }
        pub async fn returnAny(&self) -> Box<dyn std::any::Any + Send> {
            delay().await;
            Box::new(ValueClass("foo".into()))
        }
        pub async fn returnValueClassPrimitiveValue(&self) -> ValueClassPrimitiveValue {
            delay().await;
            ValueClassPrimitiveValue(0)
        }
        pub async fn returnNullableValueClassPrimitiveValue(
            &self,
        ) -> Option<ValueClassPrimitiveValue> {
            delay().await;
            None
        }
        pub async fn returnNullableValueClassPrimitiveValueNull(
            &self,
        ) -> Option<ValueClassPrimitiveValue> {
            delay().await;
            Some(ValueClassPrimitiveValue(0))
        }
        pub async fn returnNullableValueClassNullableValue(
            &self,
        ) -> Option<ValueClassNullableValue> {
            delay().await;
            None
        }
        pub async fn returnNullableValueClassNullableValueNull(
            &self,
        ) -> Option<ValueClassNullableValue> {
            delay().await;
            None
        }
        pub async fn returnNullableGenericValueClass(&self) -> Option<GenericValueClass<String>> {
            delay().await;
            None
        }
        pub async fn returnNestedValueClass(&self) -> NestedValueClass {
            delay().await;
            NestedValueClass(ValueClass("foo".into()))
        }
        pub async fn returnNullableNestedValueClassPrimitiveValue(
            &self,
        ) -> Option<NestedValueClassPrimitiveValue> {
            delay().await;
            None
        }
        pub async fn returnNullableNestedValueClassNullableValue(
            &self,
        ) -> Option<NestedValueClassNullableValue> {
            delay().await;
            None
        }
        pub async fn returnNullableNonNullGenericValueClass(
            &self,
        ) -> Option<NonNullGenericValueClass<String>> {
            delay().await;
            None
        }
        pub async fn returnNullableResult(&self) -> Option<Result<String, String>> {
            delay().await;
            None
        }
    }

    /// Targets whose advice proceeds (`MethodInterceptor { it.proceed() }`).
    pub struct ProceedBean;

    #[advised]
    impl ProceedBean {
        pub async fn returnValueClassPrimitiveValue(&self) -> ValueClassPrimitiveValue {
            delay().await;
            ValueClassPrimitiveValue(0)
        }
    }

    /// `AnyBean` / `ValueClassOverridingAnyBean`: Kotlin's covariant `ValueClass` override of
    /// `returnValue(): Any` is a boxed `Any` holding a `ValueClass`.
    pub trait AnyBean {
        fn returnValue(&self) -> impl std::future::Future<Output = Box<dyn std::any::Any + Send>>;
    }

    pub struct OverridingAnyBean;

    #[advised]
    impl AnyBean for OverridingAnyBean {
        async fn returnValue(&self) -> Box<dyn std::any::Any + Send> {
            delay().await;
            Box::new(ValueClass("foo".into()))
        }
    }

    /// `ValueClassBean` / `ValueClassOverridingValueClassBean`.
    pub trait ValueClassBean {
        fn returnValue(&self) -> impl std::future::Future<Output = ValueClass>;
    }

    pub struct OverridingValueClassBean;

    #[advised]
    impl ValueClassBean for OverridingValueClassBean {
        async fn returnValue(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
    }

    #[advised]
    impl ValueClassBean for ProceedBean {
        async fn returnValue(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
    }

    /// `GenericBean<T>` / `ValueClassOverridingGenericBean : GenericBean<ValueClass>`.
    pub trait GenericBean<T> {
        fn returnValue(&self) -> impl std::future::Future<Output = T>;
    }

    pub struct OverridingGenericBean;

    #[advised]
    impl GenericBean<ValueClass> for OverridingGenericBean {
        async fn returnValue(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
    }

    /// `private value class PrivateValueClass` (visible to the advice in this crate only).
    #[derive(Debug, PartialEq)]
    pub(crate) struct PrivateValueClass(pub(crate) String);

    pub(crate) struct PrivateValueClassBean;

    #[advised]
    impl PrivateValueClassBean {
        async fn returnValue(&self) -> PrivateValueClass {
            delay().await;
            PrivateValueClass("foo".into())
        }
    }

    pub async fn private_value_class_is_replaced() -> bool {
        PrivateValueClassBean.returnValue().await == PrivateValueClass("bar".into())
    }
}

#[allow(non_snake_case)]
pub mod cglib_values {
    use std::time::Duration;
    use ultrafast_aop::advised;

    pub(crate) use super::values::PrivateValueClass;
    pub use super::values::{
        GenericValueClass, NestedValueClass, NestedValueClassNullableValue,
        NestedValueClassPrimitiveValue, NonNullGenericValueClass, ValueClass,
        ValueClassNullableValue, ValueClassPrimitiveValue,
    };

    async fn delay() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    /// `TestBeanImpl`: what the target would return if the advice proceeded.
    pub struct OpenValueBean;

    #[advised]
    impl OpenValueBean {
        pub async fn returnValueClass(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
        pub async fn returnNullableValueClass(&self) -> Option<ValueClass> {
            delay().await;
            None
        }
        pub async fn returnNullableValueClassNull(&self) -> Option<ValueClass> {
            delay().await;
            Some(ValueClass("foo".into()))
        }
        pub async fn returnValueClassNullableValue(&self) -> ValueClassNullableValue {
            delay().await;
            ValueClassNullableValue(None)
        }
        pub async fn returnValueClassNullableValueNull(&self) -> ValueClassNullableValue {
            delay().await;
            ValueClassNullableValue(Some("foo".into()))
        }
        pub async fn returnResult(&self) -> Result<String, String> {
            delay().await;
            Ok("foo".into())
        }
        pub async fn returnAny(&self) -> Box<dyn std::any::Any + Send> {
            delay().await;
            Box::new(ValueClass("foo".into()))
        }
        pub async fn returnValueClassPrimitiveValue(&self) -> ValueClassPrimitiveValue {
            delay().await;
            ValueClassPrimitiveValue(0)
        }
        pub async fn returnNullableValueClassPrimitiveValue(
            &self,
        ) -> Option<ValueClassPrimitiveValue> {
            delay().await;
            None
        }
        pub async fn returnNullableValueClassPrimitiveValueNull(
            &self,
        ) -> Option<ValueClassPrimitiveValue> {
            delay().await;
            Some(ValueClassPrimitiveValue(0))
        }
        pub async fn returnNullableValueClassNullableValue(
            &self,
        ) -> Option<ValueClassNullableValue> {
            delay().await;
            None
        }
        pub async fn returnNullableValueClassNullableValueNull(
            &self,
        ) -> Option<ValueClassNullableValue> {
            delay().await;
            None
        }
        pub async fn returnNullableGenericValueClass(&self) -> Option<GenericValueClass<String>> {
            delay().await;
            None
        }
        pub async fn returnNestedValueClass(&self) -> NestedValueClass {
            delay().await;
            NestedValueClass(ValueClass("foo".into()))
        }
        pub async fn returnNullableNestedValueClassPrimitiveValue(
            &self,
        ) -> Option<NestedValueClassPrimitiveValue> {
            delay().await;
            None
        }
        pub async fn returnNullableNestedValueClassNullableValue(
            &self,
        ) -> Option<NestedValueClassNullableValue> {
            delay().await;
            None
        }
        pub async fn returnNullableNonNullGenericValueClass(
            &self,
        ) -> Option<NonNullGenericValueClass<String>> {
            delay().await;
            None
        }
        pub async fn returnNullableResult(&self) -> Option<Result<String, String>> {
            delay().await;
            None
        }
    }

    /// Targets whose advice proceeds (`MethodInterceptor { it.proceed() }`).
    pub struct OpenProceedBean;

    #[advised]
    impl OpenProceedBean {
        pub async fn returnValueClass(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
        pub async fn returnValueClassPrimitiveValue(&self) -> ValueClassPrimitiveValue {
            delay().await;
            ValueClassPrimitiveValue(0)
        }
    }

    /// `AnyBean` / `ValueClassOverridingAnyBean` (open class): Kotlin's covariant `ValueClass` override of
    /// `returnValue(): Any` is a boxed `Any` holding a `ValueClass`.
    pub trait AnyBean {
        fn returnValue(&self) -> impl std::future::Future<Output = Box<dyn std::any::Any + Send>>;
    }

    pub struct OpenOverridingAnyBean;

    #[advised]
    impl AnyBean for OpenOverridingAnyBean {
        async fn returnValue(&self) -> Box<dyn std::any::Any + Send> {
            delay().await;
            Box::new(ValueClass("foo".into()))
        }
    }

    /// `ValueClassBean` / `ValueClassOverridingValueClassBean`.
    pub trait ValueClassBean {
        fn returnValue(&self) -> impl std::future::Future<Output = ValueClass>;
    }

    pub struct OpenOverridingValueClassBean;

    #[advised]
    impl ValueClassBean for OpenOverridingValueClassBean {
        async fn returnValue(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
    }

    #[advised]
    impl ValueClassBean for OpenProceedBean {
        async fn returnValue(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
    }

    /// `GenericBean<T>` / `ValueClassOverridingGenericBean : GenericBean<ValueClass>`.
    pub trait GenericBean<T> {
        fn returnValue(&self) -> impl std::future::Future<Output = T>;
    }

    pub struct OpenOverridingGenericBean;

    #[advised]
    impl GenericBean<ValueClass> for OpenOverridingGenericBean {
        async fn returnValue(&self) -> ValueClass {
            delay().await;
            ValueClass("foo".into())
        }
    }

    pub(crate) struct OpenPrivateValueClassBean;

    #[advised]
    impl OpenPrivateValueClassBean {
        async fn returnValue(&self) -> PrivateValueClass {
            delay().await;
            PrivateValueClass("foo".into())
        }
    }

    pub struct OpenReplacingBean;

    #[advised]
    impl OpenReplacingBean {
        pub async fn returnString(&self) -> String {
            delay().await;
            "foo".into()
        }
    }

    /// `GenericParameterBean<T>` and its `open class` implementations.
    pub trait GenericParameterBean<T> {
        fn returnValue(&self, value: T) -> impl std::future::Future<Output = ValueClass>;
    }

    /// `ValueClassOverridingGenericParameterBean : GenericParameterBean<String>`.
    pub struct OverridingGenericParameterBean;

    #[advised]
    impl GenericParameterBean<String> for OverridingGenericParameterBean {
        async fn returnValue(&self, value: String) -> ValueClass {
            delay().await;
            ValueClass(value)
        }
    }

    /// `ValueClassOverloadingGenericParameterBean`: `returnValue(Int)` from the generic
    /// interface plus an overload `returnValue(String)` (a distinct name in Rust).
    pub struct OverloadingGenericParameterBean;

    #[advised]
    impl OverloadingGenericParameterBean {
        pub async fn returnValueInt(&self, value: i32) -> ValueClass {
            delay().await;
            ValueClass(value.to_string())
        }
        pub async fn returnValueString(&self, value: String) -> ValueClass {
            delay().await;
            ValueClass(value)
        }
    }

    pub async fn private_value_class_is_replaced() -> bool {
        OpenPrivateValueClassBean.returnValue().await == PrivateValueClass("bar".into())
    }
}

// ============================================================================== tests

fn aspect<A: ultrafast_aop::Aspect>() -> &'static A {
    A::aspect_of()
}

// ----------------------------------------------------- AbstractAspectJAdvisorFactoryTests

#[test]
fn abstract_aspect_j_advisor_factory_tests__named_pointcut_aspect_without_f_q_n() {
    let target = named::NamedBean { age: 65 };
    assert_eq!(target.getAge(), -1, "Around advice must apply");
    assert_eq!(target.age, 65);
}

#[test]
fn abstract_aspect_j_advisor_factory_tests__named_pointcut_aspect_with_f_q_n() {
    let target = named_fqn::FqnBean { age: 65 };
    assert_eq!(target.getAge(), -1, "Around advice must apply");
    assert_eq!(target.age, 65);
}

#[test]
fn abstract_aspect_j_advisor_factory_tests__named_pointcut_from_aspect_library() {
    let target = library::LibraryBean {
        age: 65,
        name: "tb".into(),
    };
    assert_eq!(target.getAge(), -1, "Around advice must apply");
    assert_eq!(target.age, 65);
    assert_eq!(target.getName(), "tb", "String getter is not int get*()");
}

#[test]
fn abstract_aspect_j_advisor_factory_tests__aspect_method_throws_exception_legal_on_signature() {
    let _g = lock();
    take();
    let r = std::panic::catch_unwind(|| throwing::ThrowingBean.getAge());
    let err = r.expect_err("before advice must throw");
    assert_eq!(
        err.downcast_ref::<&str>(),
        Some(&"UnsupportedOperationException")
    );
    assert!(take().is_empty(), "target must not run");
}

#[test]
fn abstract_aspect_j_advisor_factory_tests__two_advices_on_one_aspect() {
    let _g = lock();
    let itb = two_advice::TwoAdviceBean::default();
    let before = itb.age();
    itb.setName("");
    assert_eq!(itb.age(), before);
    itb.setAge(32);
    assert_eq!(itb.age(), before + 1);
    assert_eq!(
        aspect::<TwoAdviceAspect>()
            .total_calls
            .load(Ordering::SeqCst),
        before + 1
    );
}

#[test]
fn abstract_aspect_j_advisor_factory_tests__after_advice_types() {
    let _g = lock();
    take();
    assert_eq!(tracking::Echo.echo(Ok(42)), Ok(42));
    assert_eq!(
        take(),
        [
            "around - start",
            "before",
            "after returning",
            "after",
            "around - end"
        ]
    );
    assert_eq!(
        tracking::Echo.echo(Err("FileNotFoundException".into())),
        Err("FileNotFoundException".into())
    );
    assert_eq!(
        take(),
        [
            "around - start",
            "before",
            "after throwing",
            "after",
            "around - end"
        ]
    );
}

#[test]
fn abstract_aspect_j_advisor_factory_tests__non_abstract_parent_aspect() {
    let proxy = incrementing::IncrementingBean { age: 42 };
    assert_eq!(proxy.getAge(), 86); // (42 + 1) * 2
}

#[test]
fn abstract_aspect_j_advisor_factory_tests__failure_without_explicit_declare_precedence() {
    assert_eq!(precedence::PrecedenceBean.getAge(), 42);
}

// ----------------------------------------------------------------- AspectProxyFactoryTests

#[test]
fn aspect_proxy_factory_tests__with_simple_aspect() {
    let bean = multiply::MultiplyBean { age: 2 };
    assert_eq!(bean.getAge(), bean.age * 2, "Multiplication did not occur");
    assert!(
        aspect::<MultiplyReturnValue>()
            .invocations
            .load(Ordering::SeqCst)
            >= 1
    );
}

#[test]
fn aspect_proxy_factory_tests__proxied_varargs_with_enum_array() {
    let _g = lock();
    let before = aspect::<LoggingAspects>().varargs.load(Ordering::SeqCst);
    assert!(varargs::VarargsBean.doWithVarargs(&[varargs::MyEnum::A, varargs::MyEnum::B]));
    assert_eq!(
        aspect::<LoggingAspects>().varargs.load(Ordering::SeqCst),
        before + 1
    );
}

#[test]
fn aspect_proxy_factory_tests__unproxied_varargs_with_enum_array() {
    let _g = lock();
    let before = aspect::<LoggingAspects>().setters.load(Ordering::SeqCst);
    assert!(varargs::SetterLoggedBean.doWithVarargs(&[varargs::MyEnum::A, varargs::MyEnum::B]));
    assert_eq!(
        aspect::<LoggingAspects>().setters.load(Ordering::SeqCst),
        before,
        "setter aspect must not apply to doWithVarargs"
    );
    varargs::SetterLoggedBean.setAge(1);
    assert_eq!(
        aspect::<LoggingAspects>().setters.load(Ordering::SeqCst),
        before + 1
    );
}

// ---------------------------------------------------------- AspectJExpressionPointcutTests

#[test]
fn aspect_j_expression_pointcut_tests__simple_advice() {
    let _g = lock();
    let counter = &aspect::<CallCountingAspect>().count;
    let start = counter.load(Ordering::SeqCst);
    let test_bean = simple::SimpleTestBean::default();
    assert_eq!(
        counter.load(Ordering::SeqCst) - start,
        0,
        "Calls should be 0"
    );
    test_bean.getAge();
    assert_eq!(
        counter.load(Ordering::SeqCst) - start,
        1,
        "Calls should be 1"
    );
    test_bean.setAge(90);
    assert_eq!(
        counter.load(Ordering::SeqCst) - start,
        1,
        "Calls should still be 1"
    );
}

// ----------------------------------------------------------- NameMatchMethodPointcutTests

#[test]
fn name_match_method_pointcut_tests__method_name_patterns_mapped_individually() {
    let _g = lock();
    let nop = &aspect::<NopInterceptor>().count;
    let base = nop.load(Ordering::SeqCst);
    let person = name_match::Person::default();
    person.getName();
    assert_eq!(nop.load(Ordering::SeqCst) - base, 0);
    person.getName();
    assert_eq!(nop.load(Ordering::SeqCst) - base, 0);
    person.echo(None);
    assert_eq!(nop.load(Ordering::SeqCst) - base, 1);
    person.setName("");
    assert_eq!(nop.load(Ordering::SeqCst) - base, 2);
    person.setAge(25);
    assert_eq!(nop.load(Ordering::SeqCst) - base, 3);
    assert_eq!(person.getAge(), 25);
}

// --------------------------------------------------------- AspectJPrecedenceComparatorTests

#[test]
fn aspect_j_precedence_comparator_tests__same_aspect_one_of_each() {
    // Same aspect: around is outermost, then before; after/after-returning run on the way
    // out (Spring 5.2.7+ ordering of advice kinds inside one aspect).
    let _g = lock();
    take();
    assert_eq!(tracking::Echo.echo(Ok(1)), Ok(1));
    let l = take();
    let pos = |s: &str| l.iter().position(|x| x == s).unwrap();
    assert!(pos("around - start") < pos("before"), "{l:?}");
    assert!(pos("before") < pos("after returning"), "{l:?}");
    assert!(pos("after") < pos("around - end"), "{l:?}");
}

#[test]
fn aspect_j_precedence_comparator_tests__higher_advisor_precedence_no_after_advice() {
    // DoublingAspect (order 10) has higher precedence than IncrementingAspect (order 20):
    // it is entered first and returns last, so it doubles the incremented value.
    let proxy = incrementing::IncrementingBean { age: 1 };
    assert_eq!(proxy.getAge(), (1 + 1) * 2);
}

#[test]
fn aspect_j_precedence_comparator_tests__lower_advisor_precedence_no_after_advice() {
    // Conversely the lower-precedence advice runs inside: it never sees the doubled value.
    let proxy = incrementing::IncrementingBean { age: 0 };
    assert_eq!(proxy.getAge(), 2, "(0 + 1) * 2, not 0 * 2 + 1");
}

// --------------------------------------------------- MethodInvocationProceedingJoinPointTests

#[test]
fn method_invocation_proceeding_join_point_tests__can_get_method_signature_from_join_point() {
    let _g = lock();
    take();
    let rec = aspect::<JoinPointRecorder>();
    rec.seen.lock().unwrap().clear();
    let itb = join_point::JpTestBean { age: 23 };
    assert_eq!(itb.getAge(), 23);
    let seen = rec.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    let jp = seen[0];
    assert!(
        jp.to_string().contains("getAge"),
        "Method named in toString"
    );
    assert_eq!(jp.method, "getAge");
    assert_eq!(jp.declaring_type, "JpTestBean");
    assert!(jp.signature.contains("fn getAge"), "{}", jp.signature);
    assert!(jp.signature.contains("-> i32"), "{}", jp.signature);
    assert_eq!(take(), ["around:execution(JpTestBean.getAge(..))"]);
}

#[test]
fn method_invocation_proceeding_join_point_tests__can_get_static_part_from_join_point() {
    let _g = lock();
    let rec = aspect::<JoinPointRecorder>();
    rec.seen.lock().unwrap().clear();
    let itb = join_point::JpTestBean { age: 1 };
    itb.getAge();
    itb.getAge();
    let seen = rec.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        seen[0], seen[1],
        "Same static part must be returned on subsequent requests"
    );
    assert_eq!(seen[0].kind, "method-execution");
    assert!(!seen[0].is_async);
    take();
}

#[test]
fn method_invocation_proceeding_join_point_tests__can_get_source_location_from_join_point() {
    let _g = lock();
    let rec = aspect::<JoinPointRecorder>();
    rec.seen.lock().unwrap().clear();
    join_point::JpTestBean { age: 1 }.getAge();
    let jp = rec.seen.lock().unwrap()[0];
    // Spring: `getSourceLocation().getWithinType() == TestBean.class`.
    assert!(jp.module_path.ends_with("join_point"), "{}", jp.module_path);
    assert_eq!(jp.declaring_type, "JpTestBean");
    take();
}

#[test]
fn method_invocation_proceeding_join_point_tests__to_short_and_long_string_formed_correctly() {
    let _g = lock();
    let rec = aspect::<JoinPointRecorder>();
    rec.seen.lock().unwrap().clear();
    let itb = join_point::JpTestBean { age: 1 };
    itb.getAge();
    itb.setName("foo");
    let seen = rec.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].short_string(), "JpTestBean.getAge(..)");
    assert_eq!(seen[0].to_string(), "execution(JpTestBean.getAge(..))");
    assert_eq!(seen[1].short_string(), "JpTestBean.setName(..)");
    assert_eq!(seen[1].to_string(), "execution(JpTestBean.setName(..))");
    let long = seen[1].long_string();
    assert!(long.starts_with(seen[1].module_path), "{long}");
    assert!(long.contains("fn setName"), "{long}");
    assert!(long.contains("&str"), "{long}");
    take();
}

// ------------------------------------------------------ AbstractProxyExceptionHandlingTests

#[test]
fn abstract_proxy_exception_handling_tests__when_there_is_one_interceptor_tests__target_throws_declared_checked_exception()
 {
    let _g = lock();
    take();
    let r = exceptions::MyClass.doSomething(true);
    assert_eq!(r, Err(exceptions::Thrown::DeclaredChecked));
    assert_eq!(take(), ["seen:DeclaredChecked"]);
}

#[test]
fn abstract_proxy_exception_handling_tests__when_there_is_one_interceptor_tests__target_throws_unchecked_exception()
 {
    let _g = lock();
    take();
    let r = std::panic::catch_unwind(|| exceptions::MyClass.doSomethingUnchecked());
    let err = r.expect_err("the caller must see the unchecked exception");
    assert_eq!(err.downcast_ref::<&str>(), Some(&"RuntimeException"));
    assert_eq!(take(), ["seen:\"panic\""]);
}

// --------------------------------------------------------- JdkDynamicAopProxyKotlinTests

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_proceed() {
    let _g = TEST_LOCK.lock().await;
    take();
    assert_eq!(
        suspending::TestBeanImpl.returnValueClass().await,
        suspending::ValueClass("foo".into())
    );
    assert_eq!(take(), ["suspend:returnValueClass"]);
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_string() {
    assert_eq!(suspending::ReplacingBean.returnString().await, "bar");
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_null()
 {
    assert_eq!(values::ValueBean.returnNullableValueClassNull().await, None);
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_result() {
    assert_eq!(
        values::ValueBean.returnResult().await.ok().as_deref(),
        Some("bar")
    );
}

// ------------------------------------------------------------- CglibAopProxyKotlinTests

#[test]
fn cglib_aop_proxy_kotlin_tests__proxied_invocation() {
    let _g = lock();
    let calls = &aspect::<ProceedingAspect>().sync_calls;
    let before = calls.load(Ordering::SeqCst);
    assert_eq!(suspending::MyKotlinBean.capitalize("foo"), "FOO");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        before + 1,
        "call went through advice"
    );
}

#[test]
fn cglib_aop_proxy_kotlin_tests__proxied_unchecked_exception() {
    let _g = lock();
    let calls = &aspect::<ProceedingAspect>().sync_calls;
    let before = calls.load(Ordering::SeqCst);
    let r = std::panic::catch_unwind(|| suspending::MyKotlinBean.uncheckedException());
    let err = r.expect_err("IllegalStateException must reach the caller");
    assert_eq!(err.downcast_ref::<&str>(), Some(&"IllegalStateException"));
    assert_eq!(calls.load(Ordering::SeqCst), before + 1);
}

#[test]
fn cglib_aop_proxy_kotlin_tests__proxied_checked_exception() {
    let _g = lock();
    let calls = &aspect::<ProceedingAspect>().sync_calls;
    let before = calls.load(Ordering::SeqCst);
    assert_eq!(
        suspending::MyKotlinBean.checkedException(),
        Err(suspending::CheckedException)
    );
    assert_eq!(calls.load(Ordering::SeqCst), before + 1);
}

// --------------------------------------------------------------- ThrowsAdviceInterceptorTests

#[test]
fn throws_advice_interceptor_tests__not_invoked() {
    let _g = lock();
    let th = &aspect::<MyThrowsHandler>().calls;
    let before = th.load(Ordering::SeqCst);
    assert_eq!(throws_advice::Target.call(None), Ok(7));
    assert_eq!(th.load(Ordering::SeqCst), before);
}

#[test]
fn throws_advice_interceptor_tests__handler_method_throws_exception() {
    let _g = lock();
    let th = &aspect::<MyThrowsHandler>().calls;
    let before = th.load(Ordering::SeqCst);
    let r = std::panic::catch_unwind(|| {
        throws_advice::Target.call(Some(throws_advice::Failure::RemoteConnect))
    });
    let err = r.expect_err("the handler's own throwable must reach the caller");
    assert_eq!(err.downcast_ref::<&str>(), Some(&"handler Throwable"));
    assert_eq!(th.load(Ordering::SeqCst), before + 1);
}

// --------------------------------------------------------- AspectJPrecedenceComparatorTests

#[test]
fn aspect_j_precedence_comparator_tests__same_aspect_no_after_advice() {
    let _g = lock();
    take();
    assert_eq!(precedence_same::MessageService.getMessage(), "test");
    // advisor1 (early before) sorted before advisor2 (late before); the around advice of
    // the same aspect sorted before the late before advice.
    assert_eq!(take(), ["around", "before(early)", "before(late)"]);
}

// ----------------------------------------------------------- NameMatchMethodPointcutTests

#[test]
fn name_match_method_pointcut_tests__method_name_patterns_mapped_as_varargs() {
    let _g = lock();
    let nop = &aspect::<VarargsNopInterceptor>().count;
    let base = nop.load(Ordering::SeqCst);
    let person = name_match_varargs::VarargsPerson::default();
    person.getName();
    assert_eq!(nop.load(Ordering::SeqCst) - base, 0);
    person.setName("");
    assert_eq!(nop.load(Ordering::SeqCst) - base, 1);
    person.echo(None);
    assert_eq!(nop.load(Ordering::SeqCst) - base, 2);
}

// ------------------------------------------- JdkDynamicAopProxyKotlinTests (replacements)

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class() {
    assert_eq!(
        values::ValueBean.returnValueClass().await,
        values::ValueClass("bar".into())
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class() {
    assert_eq!(
        values::ValueBean.returnNullableValueClass().await,
        Some(values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_nullable_value()
 {
    assert_eq!(
        values::ValueBean.returnValueClassNullableValue().await,
        values::ValueClassNullableValue(Some("bar".into()))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_nullable_value_null()
 {
    assert_eq!(
        values::ValueBean.returnValueClassNullableValueNull().await,
        values::ValueClassNullableValue(None)
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_any_advice_return_value_class()
 {
    let any = values::ValueBean.returnAny().await;
    assert_eq!(
        any.downcast_ref::<values::ValueClass>(),
        Some(&values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_primitive_value()
 {
    assert_eq!(
        values::ValueBean.returnValueClassPrimitiveValue().await,
        values::ValueClassPrimitiveValue(1)
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_primitive_value_proceed()
 {
    assert_eq!(
        values::ProceedBean.returnValueClassPrimitiveValue().await,
        values::ValueClassPrimitiveValue(0)
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_primitive_value()
 {
    assert_eq!(
        values::ValueBean
            .returnNullableValueClassPrimitiveValue()
            .await,
        Some(values::ValueClassPrimitiveValue(1))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_primitive_value_null()
 {
    assert_eq!(
        values::ValueBean
            .returnNullableValueClassPrimitiveValueNull()
            .await,
        None
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_nullable_value()
 {
    assert_eq!(
        values::ValueBean
            .returnNullableValueClassNullableValue()
            .await,
        Some(values::ValueClassNullableValue(Some("bar".into())))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_nullable_value_null()
 {
    assert_eq!(
        values::ValueBean
            .returnNullableValueClassNullableValueNull()
            .await,
        Some(values::ValueClassNullableValue(None))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_generic_value_class()
 {
    assert_eq!(
        values::ValueBean.returnNullableGenericValueClass().await,
        Some(values::GenericValueClass("bar".to_string()))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nested_value_class() {
    assert_eq!(
        values::ValueBean.returnNestedValueClass().await,
        values::NestedValueClass(values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_nested_value_class_primitive_value()
 {
    assert_eq!(
        values::ValueBean
            .returnNullableNestedValueClassPrimitiveValue()
            .await,
        Some(values::NestedValueClassPrimitiveValue(
            values::ValueClassPrimitiveValue(1)
        ))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_nested_value_class_nullable_value()
 {
    assert_eq!(
        values::ValueBean
            .returnNullableNestedValueClassNullableValue()
            .await,
        Some(values::NestedValueClassNullableValue(
            values::ValueClassNullableValue(Some("bar".into()))
        ))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_non_null_generic_value_class()
 {
    assert_eq!(
        values::ValueBean
            .returnNullableNonNullGenericValueClass()
            .await,
        Some(values::NonNullGenericValueClass("bar".to_string()))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_result() {
    assert_eq!(
        values::ValueBean.returnNullableResult().await,
        Some(Ok("bar".to_string()))
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_value_class()
 {
    use values::ValueClassBean;
    assert_eq!(
        values::OverridingValueClassBean.returnValue().await,
        values::ValueClass("bar".into())
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_value_class_proceed()
 {
    use values::ValueClassBean;
    assert_eq!(
        values::ProceedBean.returnValue().await,
        values::ValueClass("foo".into())
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_generic()
 {
    use values::GenericBean;
    assert_eq!(
        values::OverridingGenericBean.returnValue().await,
        values::ValueClass("bar".into())
    );
}

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_private_value_class() {
    assert!(values::private_value_class_is_replaced().await);
}

// ------------------------------------------------ CglibAopProxyKotlinTests (open classes)

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class() {
    assert_eq!(
        cglib_values::OpenValueBean.returnValueClass().await,
        values::ValueClass("bar".into())
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class() {
    assert_eq!(
        cglib_values::OpenValueBean.returnNullableValueClass().await,
        Some(values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_nullable_value() {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnValueClassNullableValue()
            .await,
        values::ValueClassNullableValue(Some("bar".into()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_nullable_value_null()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnValueClassNullableValueNull()
            .await,
        values::ValueClassNullableValue(None)
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_any_advice_return_value_class()
{
    let any = cglib_values::OpenValueBean.returnAny().await;
    assert_eq!(
        any.downcast_ref::<values::ValueClass>(),
        Some(&values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_primitive_value() {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnValueClassPrimitiveValue()
            .await,
        values::ValueClassPrimitiveValue(1)
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_primitive_value_proceed()
 {
    assert_eq!(
        cglib_values::OpenProceedBean
            .returnValueClassPrimitiveValue()
            .await,
        values::ValueClassPrimitiveValue(0)
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_primitive_value()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableValueClassPrimitiveValue()
            .await,
        Some(values::ValueClassPrimitiveValue(1))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_primitive_value_null()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableValueClassPrimitiveValueNull()
            .await,
        None
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_nullable_value()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableValueClassNullableValue()
            .await,
        Some(values::ValueClassNullableValue(Some("bar".into())))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_nullable_value_null()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableValueClassNullableValueNull()
            .await,
        Some(values::ValueClassNullableValue(None))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_generic_value_class() {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableGenericValueClass()
            .await,
        Some(values::GenericValueClass("bar".to_string()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nested_value_class() {
    assert_eq!(
        cglib_values::OpenValueBean.returnNestedValueClass().await,
        values::NestedValueClass(values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_nested_value_class_primitive_value()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableNestedValueClassPrimitiveValue()
            .await,
        Some(values::NestedValueClassPrimitiveValue(
            values::ValueClassPrimitiveValue(1)
        ))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_nested_value_class_nullable_value()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableNestedValueClassNullableValue()
            .await,
        Some(values::NestedValueClassNullableValue(
            values::ValueClassNullableValue(Some("bar".into()))
        ))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_non_null_generic_value_class()
 {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableNonNullGenericValueClass()
            .await,
        Some(values::NonNullGenericValueClass("bar".to_string()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_result() {
    assert_eq!(
        cglib_values::OpenValueBean.returnNullableResult().await,
        Some(Ok("bar".to_string()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_value_class()
 {
    use cglib_values::ValueClassBean;
    assert_eq!(
        cglib_values::OpenOverridingValueClassBean
            .returnValue()
            .await,
        values::ValueClass("bar".into())
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_value_class_proceed()
 {
    use cglib_values::ValueClassBean;
    assert_eq!(
        cglib_values::OpenProceedBean.returnValue().await,
        values::ValueClass("foo".into())
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_generic()
{
    use cglib_values::GenericBean;
    assert_eq!(
        cglib_values::OpenOverridingGenericBean.returnValue().await,
        values::ValueClass("bar".into())
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_private_value_class() {
    assert!(cglib_values::private_value_class_is_replaced().await);
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_generic_parameter()
 {
    use cglib_values::GenericParameterBean;
    assert_eq!(
        cglib_values::OverridingGenericParameterBean
            .returnValue("foo".to_string())
            .await,
        values::ValueClass("bar".into())
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overloading_generic_parameter()
 {
    let bean = cglib_values::OverloadingGenericParameterBean;
    assert_eq!(bean.returnValueString("foo".into()).await.0, "bar");
    // The Int overload is a different join point: not advised.
    assert_eq!(bean.returnValueInt(1).await.0, "1");
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_proceed() {
    assert_eq!(
        cglib_values::OpenProceedBean.returnValueClass().await,
        values::ValueClass("foo".into())
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_result() {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnResult()
            .await
            .ok()
            .as_deref(),
        Some("bar")
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_nullable_value_class_null() {
    assert_eq!(
        cglib_values::OpenValueBean
            .returnNullableValueClassNull()
            .await,
        None
    );
}

// ----------------------------------------------- AbstractProxyExceptionHandlingTests (no advice)

#[test]
fn abstract_proxy_exception_handling_tests__when_there_are_no_interceptors_tests__target_throws_declared_checked_exception()
 {
    assert_eq!(
        exceptions_plain::PlainClass.doSomething(),
        Err(exceptions_plain::DeclaredCheckedException)
    );
}

#[test]
fn abstract_proxy_exception_handling_tests__when_there_are_no_interceptors_tests__target_throws_unchecked_exception()
 {
    let r = std::panic::catch_unwind(|| exceptions_plain::PlainClass.doSomethingUnchecked());
    let err = r.expect_err("the caller must see the unchecked exception itself");
    assert_eq!(err.downcast_ref::<&str>(), Some(&"RuntimeException"));
}

// ---------------------------------------- AspectJPrecedenceComparatorTests (after advice)

#[test]
fn aspect_j_precedence_comparator_tests__higher_advisor_precedence_after_advice() {
    let _g = lock();
    take();
    assert_eq!(prec::Svc.higherAfter(), "test");
    // The higher-precedence after advice is outermost: it runs last on the way out.
    assert_eq!(
        take(),
        [
            "around-start(low)",
            "body",
            "around-end(low)",
            "after(high)"
        ]
    );
}

#[test]
fn aspect_j_precedence_comparator_tests__lower_advisor_precedence_after_advice() {
    let _g = lock();
    take();
    assert_eq!(prec::Svc.lowerAfter(), "test");
    assert_eq!(
        take(),
        [
            "around-start(high)",
            "body",
            "after(low)",
            "around-end(high)"
        ]
    );
}

#[test]
fn aspect_j_precedence_comparator_tests__same_aspect_after_advice() {
    let _g = lock();
    take();
    assert_eq!(prec::Svc.sameAspect(), "test");
    // Around (declared later) still sorts before after advice of the same aspect.
    assert_eq!(take(), ["around-start", "body", "after", "around-end"]);
}

#[test]
fn aspect_j_precedence_comparator_tests__same_advisor_precedence_different_aspect_no_after_advice()
{
    let _g = lock();
    take();
    assert_eq!(prec::Svc.differentAspects(), "test");
    let l = take();
    // "nothing to say about order here": both advices run once, before the body.
    assert_eq!(l.len(), 3, "{l:?}");
    assert_eq!(l[2], "body");
    assert!(l[..2].contains(&"someAspect:before".to_string()), "{l:?}");
    assert!(
        l[..2].contains(&"someOtherAspect:before".to_string()),
        "{l:?}"
    );
}

#[test]
fn aspect_j_precedence_comparator_tests__same_advisor_precedence_different_aspect_after_advice() {
    let _g = lock();
    take();
    assert_eq!(prec::Svc.differentAspectsAfter(), "test");
    let l = take();
    assert_eq!(l.len(), 3, "{l:?}");
    let count = |x: &str| l.iter().filter(|s| *s == x).count();
    assert_eq!(count("someAspect:after"), 1, "{l:?}");
    assert_eq!(count("someOtherAspect:around"), 1, "{l:?}");
    let body = l.iter().position(|s| s == "body").unwrap();
    let after = l.iter().position(|s| s == "someAspect:after").unwrap();
    assert!(body < after, "after advice runs after the body: {l:?}");
}

// -------------------------------------------------- TrickyAspectJPointcutExpressionTests

fn tricky_count(f: impl FnOnce() -> Result<String, tricky::TestException>) -> (usize, usize) {
    let a = aspect::<LogUserAdvice>();
    let (b0, t0) = (
        a.count_before.load(Ordering::SeqCst),
        a.count_throws.load(Ordering::SeqCst),
    );
    let r = f();
    let e = r.expect_err("TestException expected");
    assert!(e.0.contains("TestServiceImpl"), "{e:?}");
    (
        a.count_before.load(Ordering::SeqCst) - b0,
        a.count_throws.load(Ordering::SeqCst) - t0,
    )
}

#[test]
fn tricky_aspect_j_pointcut_expression_tests__manual_proxy_java_with_unconditional_pointcut() {
    use tricky::TestService;
    let _g = lock();
    assert_eq!(
        tricky_count(|| tricky::UnconditionalServiceImpl.say_hello()),
        (1, 1)
    );
}

#[test]
fn tricky_aspect_j_pointcut_expression_tests__manual_proxy_java_with_dynamic_pointcut() {
    use tricky::TestService;
    let _g = lock();
    assert_eq!(tricky_count(|| tricky::TestServiceImpl.say_hello()), (1, 1));
}

// ----------------------------------------------------------- NameMatchMethodPointcutTests

#[test]
fn name_match_method_pointcut_tests__no_mapped_method_name_patterns() {
    let _g = lock();
    let nop = &aspect::<UnmappedNopInterceptor>().count;
    let base = nop.load(Ordering::SeqCst);
    let person = name_match_none::PlainPerson;
    person.getName();
    person.setName("");
    person.echo(None);
    assert_eq!(nop.load(Ordering::SeqCst), base);
    assert_eq!(base, 0);
}

// ------------------------------------------ Kotlin proxy tests: overriding `Any`, `String`

#[tokio::test]
async fn jdk_dynamic_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_any()
 {
    use values::AnyBean;
    let v = values::OverridingAnyBean.returnValue().await;
    assert_eq!(
        v.downcast_ref::<values::ValueClass>(),
        Some(&values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_value_class_overriding_any() {
    use cglib_values::AnyBean;
    let v = cglib_values::OpenOverridingAnyBean.returnValue().await;
    assert_eq!(
        v.downcast_ref::<values::ValueClass>(),
        Some(&values::ValueClass("bar".into()))
    );
}

#[tokio::test]
async fn cglib_aop_proxy_kotlin_tests__proxied_suspended_invocation_string() {
    assert_eq!(cglib_values::OpenReplacingBean.returnString().await, "bar");
}
