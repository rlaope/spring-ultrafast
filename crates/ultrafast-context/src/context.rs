//! The application context. Spring: `org.springframework.context.ApplicationContext`,
//! `AnnotationConfigApplicationContext`, `AbstractApplicationContext#refresh/close`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ultrafast_beans::{
    BeanDefinition, BeanFactoryPostProcessor, BeanPostProcessor, BeansError,
    DefaultListableBeanFactory, Instance, ObjectProvider, Scope,
};
use ultrafast_core::{EnvError, OrderComparator, StandardEnvironment, TypeKey};

use crate::env::ProfileCondition;
use crate::event::{
    ContextClosedEvent, ContextRefreshedEvent, ContextStartedEvent, ContextStoppedEvent,
    EventListenerError, SimpleApplicationEventMulticaster,
};
use crate::lifecycle;
use crate::registry::{self, ApplicationContextInitializer};

/// Context errors. `Display` names the Spring exception.
#[derive(Debug, thiserror::Error)]
pub enum ContextError {
    /// A bean error raised during refresh or lookup.
    #[error(transparent)]
    Beans(#[from] BeansError),
    /// Spring: `org.springframework.context.ApplicationContextException`.
    #[error("ApplicationContextException: {0}")]
    ApplicationContext(String),
    /// An environment error (placeholder, profile expression, binding, config file).
    #[error(transparent)]
    Environment(#[from] EnvError),
    /// An event listener failed (Spring rethrows the listener's exception).
    #[error(transparent)]
    Event(#[from] EventListenerError),
}

impl ContextError {
    /// The underlying bean error, if any.
    pub fn as_beans(&self) -> Option<&BeansError> {
        match self {
            ContextError::Beans(b) => Some(b),
            _ => None,
        }
    }
}

/// Everything `prepare` hands to the context.
struct Prepared {
    bf: DefaultListableBeanFactory,
    bfpps: Vec<Arc<dyn BeanFactoryPostProcessor>>,
    validate: bool,
    env: Arc<StandardEnvironment>,
    multicaster: SimpleApplicationEventMulticaster,
    parent: Option<ApplicationContext>,
}

type Customizer = Box<dyn FnOnce(&DefaultListableBeanFactory) -> Result<(), BeansError> + Send>;

/// Builder for [`ApplicationContext`]. Spring: `new AnnotationConfigApplicationContext()` +
/// `register`/`scan`/`registerBean` before `refresh()`.
pub struct ApplicationContextBuilder {
    bf: DefaultListableBeanFactory,
    scan: Vec<String>,
    scan_all: bool,
    exclude: Vec<String>,
    initializers: Vec<Arc<dyn ApplicationContextInitializer>>,
    bfpps: Vec<Arc<dyn BeanFactoryPostProcessor>>,
    customizers: Vec<Customizer>,
    validate: bool,
    started_inventory_initializers: bool,
    env: Option<Arc<StandardEnvironment>>,
    multicaster: SimpleApplicationEventMulticaster,
    parent: Option<ApplicationContext>,
}

impl Default for ApplicationContextBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ApplicationContextBuilder {
    /// Empty builder.
    pub fn new() -> Self {
        ApplicationContextBuilder {
            bf: DefaultListableBeanFactory::new(),
            scan: Vec::new(),
            scan_all: false,
            exclude: Vec::new(),
            initializers: Vec::new(),
            bfpps: Vec::new(),
            customizers: Vec::new(),
            validate: true,
            started_inventory_initializers: false,
            env: None,
            multicaster: SimpleApplicationEventMulticaster::new(),
            parent: None,
        }
    }

    /// Spring: `setParent`. The child's environment merges the parent's (Spring:
    /// `ConfigurableEnvironment#merge`) and events published in the child also reach the parent.
    pub fn parent(mut self, parent: &ApplicationContext) -> Self {
        self.bf = DefaultListableBeanFactory::with_parent(parent.bf.clone());
        self.parent = Some(parent.clone());
        self
    }

    /// Spring: `setEnvironment`. Default: `StandardEnvironment::new()` (environment variables
    /// only); `run::<App>()` uses the Spring Boot style environment from
    /// [`crate::environment_for`] (args, env vars, `application*.yml`).
    pub fn environment(mut self, env: StandardEnvironment) -> Self {
        self.env = Some(Arc::new(env));
        self
    }

    /// [`environment`](Self::environment) with a shared environment.
    pub fn shared_environment(mut self, env: Arc<StandardEnvironment>) -> Self {
        self.env = Some(env);
        self
    }

    /// Spring: `getEnvironment`. Creates the default environment on first use, so initializers
    /// can add property sources or activate profiles before components are registered.
    pub fn get_environment(&mut self) -> Arc<StandardEnvironment> {
        self.env
            .get_or_insert_with(|| Arc::new(StandardEnvironment::new()))
            .clone()
    }

    /// The event multicaster. Listeners added before `refresh()` also receive
    /// `ContextRefreshedEvent`.
    pub fn event_multicaster(&self) -> &SimpleApplicationEventMulticaster {
        &self.multicaster
    }

    /// Spring: `addApplicationListener` with a lambda listener for events of type `E`.
    pub fn add_application_listener<E: Send + Sync + 'static>(
        self,
        f: impl Fn(&E) -> Result<(), ultrafast_core::BoxError> + Send + Sync + 'static,
    ) -> Self {
        self.multicaster.add_listener::<E>(f);
        self
    }

    /// The bean factory being configured.
    pub fn bean_factory(&self) -> &DefaultListableBeanFactory {
        &self.bf
    }

    /// Registers every component in the binary. Scanning (this or [`scan`](Self::scan)) also runs
    /// every `InitializerRegistration`.
    pub fn scan_all(mut self) -> Self {
        self.scan_all = true;
        self
    }

    /// Spring: `scan(basePackages)`: registers components whose module path starts with `prefix`
    /// (e.g. `"my_app::web"`).
    pub fn scan(mut self, prefix: &str) -> Self {
        self.scan.push(prefix.to_string());
        self
    }

    /// Scans the module tree of an `#[application]` type. Spring Boot: `@SpringBootApplication`
    /// scanning the package of the annotated class and below.
    pub fn application<A: crate::Application>(self) -> Self {
        A::configure(self.scan(A::BASE_MODULE))
    }

    /// Excludes components whose type path starts with `prefix` from scanning.
    /// Spring: `@ComponentScan(excludeFilters = ...)`.
    pub fn exclude(mut self, prefix: &str) -> Self {
        self.exclude.push(prefix.to_string());
        self
    }

    /// Spring: `register(componentClass)`: registers a `#[component]`/`#[configuration]` type
    /// (and its `#[bean]` methods) without scanning.
    pub fn register<C: crate::Component>(mut self) -> Self {
        for def in C::definitions() {
            self = self.register_definition(def);
        }
        self
    }

    /// Spring: `registerBeanDefinition`. A definition with a `#[profile]` condition that does
    /// not match the active profiles is skipped (Spring: `ConditionEvaluator`).
    pub fn register_definition(self, def: BeanDefinition) -> Self {
        self.customize(move |bf| {
            let env = bf.inject::<StandardEnvironment>(None, None)?;
            let accept =
                ProfileCondition::accepts(&def, &env).map_err(|e| BeansError::User(Box::new(e)))?;
            if accept {
                bf.register_bean_definition(def)?;
            }
            Ok(())
        })
    }

    /// Spring: `registerBean(Class, Supplier)` with a name.
    pub fn register_bean<T: ?Sized + Send + Sync + 'static>(
        self,
        name: &str,
        f: impl Fn() -> Arc<T> + Send + Sync + 'static,
    ) -> Self {
        let def = BeanDefinition::builder::<T>(name).supplier(f).build();
        self.register_definition(def)
    }

    /// Spring: `getBeanFactory().registerSingleton(name, obj)`.
    pub fn register_singleton<T: ?Sized + Send + Sync + 'static>(
        self,
        name: &str,
        value: Arc<T>,
    ) -> Self {
        let name = name.to_string();
        self.customize(move |bf| bf.register_singleton(&name, value))
    }

    /// Registers an existing `SmartLifecycle` object as a singleton (Spring:
    /// `registerSingleton` of a `SmartLifecycle` instance).
    pub fn register_smart_lifecycle<T: crate::SmartLifecycle + 'static>(
        self,
        name: &str,
        value: Arc<T>,
    ) -> Self {
        self.register_existing(name, value, crate::LifecycleRegistration::smart::<T>())
    }

    /// Registers an existing plain `Lifecycle` object as a singleton.
    pub fn register_lifecycle<T: crate::Lifecycle + 'static>(
        self,
        name: &str,
        value: Arc<T>,
    ) -> Self {
        self.register_existing(name, value, crate::LifecycleRegistration::plain::<T>())
    }

    fn register_existing<T: Send + Sync + 'static>(
        self,
        name: &str,
        value: Arc<T>,
        reg: crate::LifecycleRegistration,
    ) -> Self {
        let name = name.to_string();
        self.customize(move |bf| {
            bf.register_singleton(&name, value)?;
            bf.update_bean_definition(&name, |d| reg.attach(d))
        })
    }

    /// Spring: `addBeanFactoryPostProcessor`.
    pub fn bean_factory_post_processor(mut self, p: Arc<dyn BeanFactoryPostProcessor>) -> Self {
        self.bfpps.push(p);
        self
    }

    /// Spring: `getBeanFactory().addBeanPostProcessor`.
    pub fn bean_post_processor(self, p: Arc<dyn BeanPostProcessor>) -> Self {
        self.customize(move |bf| {
            bf.add_bean_post_processor(p);
            Ok(())
        })
    }

    /// Spring: `getBeanFactory().registerScope`.
    pub fn scope(self, name: &str, scope: Arc<dyn Scope>) -> Self {
        let name = name.to_string();
        self.customize(move |bf| {
            bf.register_scope(&name, scope);
            Ok(())
        })
    }

    /// Spring: `ApplicationContextInitializer` added to the context.
    pub fn initializer(mut self, i: Arc<dyn ApplicationContextInitializer>) -> Self {
        self.initializers.push(i);
        self
    }

    /// Arbitrary bean factory customization, applied in order before refresh.
    pub fn customize(
        mut self,
        f: impl FnOnce(&DefaultListableBeanFactory) -> Result<(), BeansError> + Send + 'static,
    ) -> Self {
        self.customizers.push(Box::new(f));
        self
    }

    /// Spring: `setAllowBeanDefinitionOverriding`.
    pub fn allow_bean_definition_overriding(self, allow: bool) -> Self {
        self.bf.set_allow_bean_definition_overriding(allow);
        self
    }

    /// Disables up-front graph validation (errors then surface when the bean is created).
    pub fn skip_validation(mut self) -> Self {
        self.validate = false;
        self
    }

    fn prepare(mut self) -> Result<Prepared, ContextError> {
        let env = self.get_environment();
        if let Some(p) = &self.parent {
            env.merge(&p.get_environment())?;
        }
        self.bf
            .register_resolvable_dependency::<StandardEnvironment>(env.clone());
        let scanning = self.scan_all || !self.scan.is_empty();
        if scanning && !self.started_inventory_initializers {
            self.started_inventory_initializers = true;
            for r in registry::initializers() {
                (r.init)(&mut self)?;
            }
        }
        for i in std::mem::take(&mut self.initializers) {
            i.initialize(&mut self)?;
        }
        if self.scan_all || !self.scan.is_empty() {
            for c in registry::components() {
                let selected =
                    self.scan_all || self.scan.iter().any(|p| c.module.starts_with(p.as_str()));
                let excluded = self
                    .exclude
                    .iter()
                    .any(|p| c.type_path.starts_with(p.as_str()));
                if selected && !excluded {
                    for def in (c.define)() {
                        if ProfileCondition::accepts(&def, &env)? {
                            self.bf.register_bean_definition(def)?;
                        }
                    }
                }
            }
        }
        for f in std::mem::take(&mut self.customizers) {
            f(&self.bf)?;
        }
        Ok(Prepared {
            bf: self.bf,
            bfpps: self.bfpps,
            validate: self.validate,
            env,
            multicaster: self.multicaster,
            parent: self.parent,
        })
    }

    /// Spring: `refresh()`: post-processes definitions, validates the graph, creates non-lazy
    /// singletons (running init callbacks) and starts auto-startup `SmartLifecycle` beans.
    ///
    /// Async `#[post_construct]` callbacks are driven to completion on the calling thread.
    pub fn refresh(self) -> Result<ApplicationContext, ContextError> {
        let p = self.prepare()?;
        let ctx = ApplicationContext::new(p.bf, p.env, p.multicaster, p.parent);
        ctx.do_refresh(p.bfpps, p.validate)?;
        Ok(ctx)
    }

    /// `refresh()` for async callers: runs the refresh on a blocking thread so async lifecycle
    /// callbacks can use the tokio runtime.
    pub async fn refresh_async(self) -> Result<ApplicationContext, ContextError> {
        match tokio::runtime::Handle::try_current() {
            Ok(_) => tokio::task::spawn_blocking(move || self.refresh())
                .await
                .map_err(|e| {
                    ContextError::ApplicationContext(format!("refresh task failed: {e}"))
                })?,
            Err(_) => self.refresh(),
        }
    }
}

struct CtxInner {
    active: AtomicBool,
    closed: AtomicBool,
    env: Arc<StandardEnvironment>,
    multicaster: SimpleApplicationEventMulticaster,
    parent: Option<ApplicationContext>,
}

/// Spring: `org.springframework.context.ApplicationContext` (`GenericApplicationContext`).
///
/// Cheap to clone. The context registers itself as a resolvable dependency, so beans can inject
/// `Arc<ApplicationContext>` (Spring: `ApplicationContextAware` / autowiring the context).
#[derive(Clone)]
pub struct ApplicationContext {
    bf: DefaultListableBeanFactory,
    inner: Arc<CtxInner>,
}

impl std::fmt::Debug for ApplicationContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApplicationContext")
            .field("beans", &self.bf.get_bean_definition_count())
            .field("active", &self.is_active())
            .finish()
    }
}

impl ApplicationContext {
    /// Spring: `new AnnotationConfigApplicationContext()` (configure, then `refresh()`).
    pub fn builder() -> ApplicationContextBuilder {
        ApplicationContextBuilder::new()
    }

    fn new(
        bf: DefaultListableBeanFactory,
        env: Arc<StandardEnvironment>,
        multicaster: SimpleApplicationEventMulticaster,
        parent: Option<ApplicationContext>,
    ) -> Self {
        multicaster.set_bean_factory(bf.clone());
        ApplicationContext {
            inner: Arc::new(CtxInner {
                active: AtomicBool::new(false),
                closed: AtomicBool::new(false),
                env,
                multicaster,
                parent,
            }),
            bf,
        }
    }

    /// Spring: `getEnvironment`.
    pub fn get_environment(&self) -> Arc<StandardEnvironment> {
        self.inner.env.clone()
    }

    /// The context's event multicaster. Spring: the `applicationEventMulticaster` bean.
    pub fn event_multicaster(&self) -> &SimpleApplicationEventMulticaster {
        &self.inner.multicaster
    }

    /// Spring: `addApplicationListener` after refresh.
    pub fn add_application_listener<E: Send + Sync + 'static>(
        &self,
        f: impl Fn(&E) -> Result<(), ultrafast_core::BoxError> + Send + Sync + 'static,
    ) {
        self.inner.multicaster.add_listener::<E>(f);
    }

    /// Spring: `ApplicationEventPublisher#publishEvent`: delivers `event` to every listener for
    /// its type (programmatic listeners and `#[event_listener]` methods, in `#[order]` order),
    /// then to the parent context. Async listeners are driven to completion on this thread.
    pub fn publish_event<E: Send + Sync + 'static>(&self, event: E) -> Result<(), ContextError> {
        self.publish_arc(Arc::new(event))
    }

    fn publish_arc<E: Send + Sync + 'static>(&self, event: Arc<E>) -> Result<(), ContextError> {
        self.inner
            .multicaster
            .dispatch(event.clone(), self.is_active())?;
        if let Some(p) = &self.inner.parent {
            p.publish_arc(event)?;
        }
        Ok(())
    }

    /// `publish_event` for async callers: async `#[event_listener]` methods are awaited in order.
    pub async fn publish_event_async<E: Send + Sync + 'static>(
        &self,
        event: E,
    ) -> Result<(), ContextError> {
        let mut cur = Some(self.clone());
        while let Some(c) = cur {
            c.inner
                .multicaster
                .dispatch_async(&event, c.is_active())
                .await?;
            cur = c.inner.parent.clone();
        }
        Ok(())
    }

    fn do_refresh(
        &self,
        mut bfpps: Vec<Arc<dyn BeanFactoryPostProcessor>>,
        validate: bool,
    ) -> Result<(), ContextError> {
        let bf = &self.bf;
        bf.register_resolvable_dependency::<ApplicationContext>(Arc::new(self.clone()));
        bf.register_resolvable_dependency::<DefaultListableBeanFactory>(Arc::new(bf.clone()));
        bf.register_resolvable_dependency::<StandardEnvironment>(self.inner.env.clone());
        // Spring: `prepareRefresh` -> `validateRequiredProperties`.
        self.inner.env.validate_required_properties()?;

        // Spring: invokeBeanFactoryPostProcessors (programmatic first, then bean-defined ones by
        // PriorityOrdered/Ordered/rest).
        OrderComparator::INSTANCE.sort(&mut bfpps, |p| p.order());
        for p in &bfpps {
            p.post_process_bean_factory(bf)?;
        }
        let mut defined: Vec<_> = bf
            .get_bean_names_for_type::<dyn BeanFactoryPostProcessor>()
            .into_iter()
            .map(|n| bf.get_bean_named::<dyn BeanFactoryPostProcessor>(&n))
            .collect::<Result<_, _>>()?;
        OrderComparator::INSTANCE.sort(&mut defined, |p| p.order());
        for p in &defined {
            p.post_process_bean_factory(bf)?;
        }

        // Spring: registerBeanPostProcessors.
        for n in bf.get_bean_names_for_type::<dyn BeanPostProcessor>() {
            let p = bf.get_bean_named::<dyn BeanPostProcessor>(&n)?;
            bf.add_bean_post_processor(p);
        }

        if validate {
            bf.validate()?;
        }

        // Spring: finishBeanFactoryInitialization + finishRefresh.
        let result = bf
            .pre_instantiate_singletons()
            .map_err(ContextError::from)
            .and_then(|_| lifecycle::start_beans(bf, true).map_err(|e| self.start_failed(e)));
        let result = result.and_then(|_| {
            // Spring: finishRefresh publishes ContextRefreshedEvent.
            self.inner.multicaster.cache_bean_listeners();
            self.inner.active.store(true, Ordering::SeqCst);
            self.publish_event(ContextRefreshedEvent {
                application_context: self.clone(),
            })
        });
        if let Err(e) = result {
            // Spring: destroyBeans() + cancelRefresh() on failure.
            self.inner.active.store(false, Ordering::SeqCst);
            lifecycle::stop_beans(bf);
            bf.destroy_singletons();
            bf.clear_resolvable_dependencies();
            self.inner.multicaster.remove_all_listeners();
            return Err(e);
        }
        log::debug!(
            "ApplicationContext refreshed with {} bean definitions",
            bf.get_bean_definition_count()
        );
        Ok(())
    }

    fn start_failed(&self, e: BeansError) -> ContextError {
        match e {
            BeansError::IllegalState(m) if m.starts_with("ApplicationContextException: ") => {
                ContextError::ApplicationContext(
                    m["ApplicationContextException: ".len()..].to_string(),
                )
            }
            e => ContextError::Beans(e),
        }
    }

    /// The underlying bean factory. Spring: `getBeanFactory` / `getAutowireCapableBeanFactory`.
    pub fn bean_factory(&self) -> &DefaultListableBeanFactory {
        &self.bf
    }

    /// Spring: `isActive`.
    pub fn is_active(&self) -> bool {
        self.inner.active.load(Ordering::SeqCst)
    }

    /// Spring: `getBean(Class)`.
    pub fn get_bean<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Arc<T>, BeansError> {
        self.assert_active()?;
        self.bf.get_bean::<T>()
    }

    /// Spring: `getBean(String, Class)`.
    pub fn get_bean_named<T: ?Sized + Send + Sync + 'static>(
        &self,
        name: &str,
    ) -> Result<Arc<T>, BeansError> {
        self.assert_active()?;
        self.bf.get_bean_named::<T>(name)
    }

    /// Spring: `getBean(String)` (own-type instance).
    pub fn get_bean_instance(&self, name: &str) -> Result<Instance, BeansError> {
        self.assert_active()?;
        self.bf.get_bean_instance(name)
    }

    /// Spring: `getBeansOfType(Class)` (registration order).
    pub fn get_beans_of_type<T: ?Sized + Send + Sync + 'static>(
        &self,
    ) -> Result<Vec<(String, Arc<T>)>, BeansError> {
        self.assert_active()?;
        self.bf.get_beans_of_type::<T>()
    }

    /// Spring: `getBeanProvider(Class)`.
    pub fn get_bean_provider<T: ?Sized + Send + Sync + 'static>(&self) -> ObjectProvider<T> {
        self.bf.get_bean_provider::<T>()
    }

    /// Spring: `getBeanNamesForType(Class)`.
    pub fn get_bean_names_for_type<T: ?Sized + 'static>(&self) -> Vec<String> {
        self.bf.get_bean_names_for_type::<T>()
    }

    /// Spring: `getBeanNamesForAnnotation` (by stereotype name, e.g. `"rest_controller"`).
    pub fn get_bean_names_for_annotation(&self, stereotype: &str) -> Vec<String> {
        self.bf.get_bean_names_for_annotation(stereotype)
    }

    /// Spring: `getBeansWithAnnotation` (by stereotype name).
    pub fn get_beans_with_annotation(
        &self,
        stereotype: &str,
    ) -> Result<Vec<(String, Instance)>, BeansError> {
        self.assert_active()?;
        self.bf.get_beans_with_annotation(stereotype)
    }

    /// Spring: `containsBean`.
    pub fn contains_bean(&self, name: &str) -> bool {
        self.bf.contains_bean(name)
    }

    /// Spring: `containsBeanDefinition`.
    pub fn contains_bean_definition(&self, name: &str) -> bool {
        self.bf.contains_bean_definition(name)
    }

    /// Spring: `getBeanDefinitionNames`.
    pub fn get_bean_definition_names(&self) -> Vec<String> {
        self.bf.get_bean_definition_names()
    }

    /// Spring: `getBeanDefinitionCount`.
    pub fn get_bean_definition_count(&self) -> usize {
        self.bf.get_bean_definition_count()
    }

    /// Spring: `getAliases`.
    pub fn get_aliases(&self, name: &str) -> Vec<String> {
        self.bf.get_aliases(name)
    }

    /// Spring: `getType`.
    pub fn get_type(&self, name: &str) -> Option<TypeKey> {
        self.bf.get_type(name)
    }

    /// Spring: `isTypeMatch`.
    pub fn is_type_match<T: ?Sized + 'static>(&self, name: &str) -> bool {
        self.bf.is_type_match(name, TypeKey::of::<T>())
    }

    fn assert_active(&self) -> Result<(), BeansError> {
        if self.inner.closed.load(Ordering::SeqCst) {
            return Err(BeansError::IllegalState(
                "ApplicationContext has been closed already".into(),
            ));
        }
        Ok(())
    }

    /// Spring: `Lifecycle#start` on the context: starts every `Lifecycle` bean, including
    /// non-auto-startup ones.
    pub fn start(&self) -> Result<(), ContextError> {
        lifecycle::start_beans(&self.bf, false).map_err(|e| self.start_failed(e))?;
        self.publish_event(ContextStartedEvent {
            application_context: self.clone(),
        })
    }

    /// Spring: `Lifecycle#stop` on the context (then publishes `ContextStoppedEvent`).
    pub fn stop(&self) {
        lifecycle::stop_beans(&self.bf);
        if let Err(e) = self.publish_event(ContextStoppedEvent {
            application_context: self.clone(),
        }) {
            log::warn!("{e}");
        }
    }

    /// Spring: `Lifecycle#isRunning` on the context.
    pub fn is_running(&self) -> bool {
        lifecycle::any_running(&self.bf)
    }

    /// Spring: `close()`: stops lifecycle beans, then destroys singletons in reverse creation
    /// order (`#[pre_destroy]`, `DisposableBean::destroy`, custom destroy). Idempotent.
    pub fn close(&self) {
        if self.inner.closed.load(Ordering::SeqCst) {
            return;
        }
        // Spring: doClose publishes ContextClosedEvent before stopping and destroying beans.
        if self.is_active() {
            if let Err(e) = self.publish_event(ContextClosedEvent {
                application_context: self.clone(),
            }) {
                log::warn!(
                    "Exception thrown from ApplicationListener handling ContextClosedEvent: {e}"
                );
            }
        }
        if self.inner.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        lifecycle::stop_beans(&self.bf);
        for e in self.bf.destroy_singletons() {
            log::warn!("{e}");
        }
        self.inner.active.store(false, Ordering::SeqCst);
        self.inner.multicaster.remove_all_listeners();
        self.bf.clear_resolvable_dependencies();
    }

    /// `close()` for async callers (runs on a blocking thread so async `#[pre_destroy]`
    /// callbacks can use the runtime).
    pub async fn close_async(&self) {
        let me = self.clone();
        match tokio::runtime::Handle::try_current() {
            Ok(_) => {
                let _ = tokio::task::spawn_blocking(move || me.close()).await;
            }
            Err(_) => me.close(),
        }
    }

    /// Spring: `isClosed`.
    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::SeqCst)
    }

    /// Spring: `registerShutdownHook`: waits for SIGINT (Ctrl-C) or SIGTERM, then closes the
    /// context gracefully.
    pub async fn register_shutdown_hook(&self) {
        wait_for_signal().await;
        log::info!("Shutdown signal received, closing ApplicationContext");
        self.close_async().await;
    }
}

#[cfg(unix)]
async fn wait_for_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        }
        Err(_) => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

#[cfg(not(unix))]
async fn wait_for_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
