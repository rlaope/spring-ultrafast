# spring-context — behaviour gaps found while porting

The main run picks these up: each line is a Spring test whose behaviour ultrafast-context does not implement (or implements differently), so it was neither ported nor marked not-applicable.

- `org.springframework.context.support.GenericApplicationContextTests#accessAfterClosing` — after `close()`, `getAutowireCapableBeanFactory().getBean(..)` throws `IllegalStateException` — `ApplicationContext::close` only guards the context's own lookups; `ctx.bean_factory().get_bean::<T>()` still returns the (destroyed) singleton
- `org.springframework.context.support.GenericApplicationContextTests#getResourceWithCustomResourceLoader` — the context is a `ResourceLoader` (`getResource("file:foo")`, `addProtocolResolver`) — missing API `ApplicationContext::get_resource` / `set_resource_loader` / `add_protocol_resolver`
- `org.springframework.context.support.GenericApplicationContextTests#getResourceWithDefaultResourceLoader` — the context resolves `getResource("foo")` to a class-path resource and honours protocol resolvers — missing API `ApplicationContext::get_resource`
- `org.springframework.context.support.GenericApplicationContextTests#refreshWithRuntimeFailureOnAfterSingletonInstantiatedDisposeExistingBeans` — a failing `SmartInitializingSingleton#afterSingletonsInstantiated` aborts refresh and destroys created singletons — missing API `SmartInitializingSingleton`
