//! Lifecycle callback traits and helpers.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use ultrafast_core::BoxError;

/// Spring: `org.springframework.beans.factory.InitializingBean`.
pub trait InitializingBean: Send + Sync {
    /// Spring: `InitializingBean#afterPropertiesSet`; runs after `#[post_construct]` methods.
    fn after_properties_set(&self) -> Result<(), BoxError>;
}

/// Spring: `org.springframework.beans.factory.DisposableBean`.
pub trait DisposableBean: Send + Sync {
    /// Spring: `DisposableBean#destroy`; runs after `#[pre_destroy]` methods.
    fn destroy(&self) -> Result<(), BoxError>;
}

/// Spring: `org.springframework.beans.factory.BeanNameAware`.
pub trait BeanNameAware: Send + Sync {
    /// Spring: `BeanNameAware#setBeanName`; called right after construction.
    fn set_bean_name(&self, name: &str);
}

/// Result types accepted from lifecycle methods (`()` or `Result<(), E>`).
pub trait IntoCallbackResult {
    /// Converts into the container's callback result.
    fn into_callback_result(self) -> Result<(), BoxError>;
}

impl IntoCallbackResult for () {
    fn into_callback_result(self) -> Result<(), BoxError> {
        Ok(())
    }
}

impl<E: Into<BoxError>> IntoCallbackResult for Result<(), E> {
    fn into_callback_result(self) -> Result<(), BoxError> {
        self.map_err(Into::into)
    }
}

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn park_block_on<F: Future>(f: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut f = pin!(f);
    loop {
        match f.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => thread::park(),
        }
    }
}

/// Drives a future to completion from synchronous container code (async `#[post_construct]` /
/// `#[pre_destroy]` callbacks).
///
/// - Outside any tokio runtime: runs on a fresh current-thread tokio runtime (timers and I/O work).
/// - Inside a multi-threaded tokio runtime: `block_in_place` + the ambient runtime.
/// - Inside a current-thread runtime: the future is polled on this thread without a reactor, so
///   it must not wait on tokio timers or I/O; refresh the context from a blocking task instead.
pub fn block_on<F: Future>(f: F) -> F::Output {
    use tokio::runtime::{Handle, RuntimeFlavor};
    match Handle::try_current() {
        Ok(h) if h.runtime_flavor() == RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| h.block_on(f))
        }
        Ok(_) => park_block_on(f),
        Err(_) => match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt.block_on(f),
            Err(_) => park_block_on(f),
        },
    }
}
