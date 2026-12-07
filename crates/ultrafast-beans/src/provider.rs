//! Lazy dependency handle. Spring: `org.springframework.beans.factory.ObjectProvider`.

use std::marker::PhantomData;
use std::sync::{Arc, Weak};

use crate::factory::Inner;
use crate::{BeansError, DefaultListableBeanFactory};

/// Resolves `T` on demand instead of at construction time. Injecting it does not create a
/// creation-time edge, so it breaks construction cycles the way Spring's `ObjectProvider` does.
///
/// Holds a weak reference to the factory, so a bean keeping a provider does not keep the
/// container alive.
pub struct ObjectProvider<T: ?Sized> {
    factory: Weak<Inner>,
    qualifier: Option<String>,
    _t: PhantomData<fn() -> Arc<T>>,
}

impl<T: ?Sized> Clone for ObjectProvider<T> {
    fn clone(&self) -> Self {
        ObjectProvider {
            factory: self.factory.clone(),
            qualifier: self.qualifier.clone(),
            _t: PhantomData,
        }
    }
}

impl<T: ?Sized + Send + Sync + 'static> ObjectProvider<T> {
    pub(crate) fn new(bf: &DefaultListableBeanFactory, qualifier: Option<String>) -> Self {
        ObjectProvider {
            factory: bf.downgrade(),
            qualifier,
            _t: PhantomData,
        }
    }

    fn bf(&self) -> Result<DefaultListableBeanFactory, BeansError> {
        self.factory
            .upgrade()
            .map(DefaultListableBeanFactory::from_inner)
            .ok_or_else(|| BeansError::IllegalState("BeanFactory has been closed".into()))
    }

    /// Spring: `ObjectProvider#getObject`.
    pub fn get_object(&self) -> Result<Arc<T>, BeansError> {
        match self
            .bf()?
            .provider_unique::<T>(self.qualifier.as_deref(), false)?
        {
            Some(v) => Ok(v),
            None => Err(BeansError::no_such_type(
                std::any::type_name::<T>(),
                self.qualifier.as_deref(),
            )),
        }
    }

    /// Spring: `ObjectProvider#getIfAvailable` (`None` if no bean; error if ambiguous).
    pub fn get_if_available(&self) -> Result<Option<Arc<T>>, BeansError> {
        self.bf()?
            .provider_unique::<T>(self.qualifier.as_deref(), false)
    }

    /// Spring: `ObjectProvider#getIfUnique` (`None` if none or not unique).
    pub fn get_if_unique(&self) -> Result<Option<Arc<T>>, BeansError> {
        self.bf()?
            .provider_unique::<T>(self.qualifier.as_deref(), true)
    }

    /// Spring: `ObjectProvider#stream` (registration order, parent beans first).
    pub fn stream(&self) -> Result<Vec<Arc<T>>, BeansError> {
        self.bf()?
            .provider_all::<T>(self.qualifier.as_deref(), false)
    }

    /// Spring: `ObjectProvider#orderedStream` (sorted by `@Order`/`@Priority`).
    pub fn ordered_stream(&self) -> Result<Vec<Arc<T>>, BeansError> {
        self.bf()?
            .provider_all::<T>(self.qualifier.as_deref(), true)
    }
}
