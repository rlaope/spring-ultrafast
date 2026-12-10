//! Boot-installed proxy advice for translated services.
use std::{collections::BTreeSet, sync::Arc};
use ultrafast_context::StandardEnvironment;
use ultrafast_context_support::{Cache, CacheManager};
use ultrafast_data_host::repository;
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, Heap, JavaResult, MemberId,
    Origin, Proceed, RootedValue, Value,
};

use super::{
    beans::site,
    servlet::{UsedSites, at},
};

const SERVICE: &str = "org.springframework.stereotype.Service";
const TRANSACTIONAL: &str = "org.springframework.transaction.annotation.Transactional";
const CACHEABLE: &str = "org.springframework.cache.annotation.Cacheable";
const PAGE: &str =
    "(Lorg/springframework/data/domain/Pageable;)Lorg/springframework/data/domain/Page;";
const ALL: &str = "()Ljava/util/Collection;";
pub(super) const ENABLE: &str = "org.springframework.cache.annotation.EnableCaching";
const STATE: &str = "ultrafast.boot.Advice#state";

#[derive(Clone, Copy)]
enum Behavior {
    Transaction { read_only: bool },
    Cache { name: &'static str },
}

#[derive(Default)]
pub(super) struct Plan {
    methods: Vec<(MemberId<'static>, Behavior)>,
    proxied: BTreeSet<&'static str>,
    interface_proxy: Option<AnnotationSite>,
    enable: Option<AnnotationSite>,
    sites: UsedSites,
}

fn transaction(annotation: &AnnotationSite) -> Result<Behavior, String> {
    let mut read_only = false;
    for (name, value) in annotation.arguments {
        match (*name, value) {
            (
                "value" | "transactionManager" | "timeoutString",
                AnnotationValue::Constant("STRING", ""),
            )
            | (
                "label"
                | "rollbackFor"
                | "rollbackForClassName"
                | "noRollbackFor"
                | "noRollbackForClassName",
                AnnotationValue::Array([]),
            )
            | ("timeout", AnnotationValue::Constant("INT", "-1")) => (),
            ("propagation", AnnotationValue::Enum(value))
                if value.rsplit(['.', '#']).next() == Some("REQUIRED") => {}
            ("isolation", AnnotationValue::Enum(value))
                if value.rsplit(['.', '#']).next() == Some("DEFAULT") => {}
            ("readOnly", AnnotationValue::Constant("BOOLEAN", value)) => {
                read_only = *value == "true"
            }
            _ => {
                return Err(at(
                    annotation,
                    &format!("unsupported translated @Transactional option {name}"),
                ));
            }
        }
    }
    Ok(Behavior::Transaction { read_only })
}

fn cache(annotation: &AnnotationSite) -> Result<Behavior, String> {
    let mut cache = None;
    for (name, value) in annotation.arguments {
        match (*name, value) {
            (
                "value" | "cacheNames",
                AnnotationValue::Array([AnnotationValue::Constant("STRING", name)]),
            ) if !name.trim().is_empty() && !name.contains(['$', '#']) => {
                if cache.replace(*name).is_some_and(|prior| prior != *name) {
                    return Err(at(annotation, "conflicting @Cacheable name aliases"));
                }
            }
            ("value" | "cacheNames", AnnotationValue::Array([]))
            | (
                "key" | "keyGenerator" | "cacheManager" | "cacheResolver" | "condition" | "unless",
                AnnotationValue::Constant("STRING", ""),
            )
            | ("sync", AnnotationValue::Constant("BOOLEAN", "false")) => (),
            _ => {
                return Err(at(
                    annotation,
                    &format!("unsupported translated @Cacheable option {name}"),
                ));
            }
        }
    }
    let name = cache.ok_or_else(|| {
        at(
            annotation,
            "translated @Cacheable requires one explicit cache name",
        )
    })?;
    Ok(Behavior::Cache { name })
}

impl Plan {
    pub(super) fn build(
        metadata: &AppMetadata,
        primary: &ClassMetadata,
        repositories: &repository::Plan,
        enable: Option<AnnotationSite>,
    ) -> Result<Self, String> {
        let mut plan = Self {
            enable,
            ..Self::default()
        };
        if let Some(enable) = enable {
            for (name, value) in enable.arguments {
                match (*name, value) {
                    (
                        "proxyTargetClass",
                        AnnotationValue::Constant("BOOLEAN", "true" | "false"),
                    )
                    | ("order", AnnotationValue::Constant("INT", "2147483647")) => (),
                    ("mode", AnnotationValue::Enum(value))
                        if value.rsplit(['.', '#']).next() == Some("PROXY") => {}
                    _ => {
                        return Err(at(
                            &enable,
                            &format!("unsupported translated @EnableCaching option {name}"),
                        ));
                    }
                }
            }
            plan.sites.insert((enable.target, enable.name));
        }
        for class in metadata
            .classes
            .iter()
            .filter(|c| matches!(c.origin, Origin::Source { .. }))
        {
            for method in class.methods {
                let tx = site(method.annotations, TRANSACTIONAL);
                let cached = site(method.annotations, CACHEABLE);
                let Some(annotation) = tx.or(cached) else {
                    continue;
                };
                if repositories.installs(class.name) {
                    if method.modifiers & (1 | 2 | 8 | 16 | 1024) != (1 | 1024)
                        || tx.is_some_and(|site| !method.interceptors.contains(&site.name))
                        || cached.is_some_and(|site| !method.interceptors.contains(&site.name))
                    {
                        return Err(at(
                            annotation,
                            "translated repository advice requires a public abstract method",
                        ));
                    }
                    if let Some(tx) = tx {
                        let behavior = transaction(tx)?;
                        if !matches!(behavior, Behavior::Transaction { read_only: true }) {
                            return Err(at(
                                tx,
                                "translated repository @Transactional requires readOnly=true",
                            ));
                        }
                        plan.add(method.id, tx, behavior);
                    }
                    if let Some(cached) = cached {
                        if enable.is_none() || !matches!(method.id.descriptor, ALL | PAGE) {
                            return Err(at(
                                cached,
                                "translated repository @Cacheable requires @EnableCaching and an empty or Pageable key",
                            ));
                        }
                        plan.add(method.id, cached, cache(cached)?);
                    }
                    plan.proxied.insert(class.name);
                    continue;
                }
                // Boot's class proxy keeps the concrete type and its interface slots.
                // The generated method body still uses the target for self-invocation.
                if class.enclosing.is_some()
                    || class.modifiers & (0x0010 | 0x0200 | 0x0400) != 0
                    || (cached.is_some() && !class.interfaces.is_empty())
                    || class.superclass.is_some_and(|s| s != "java.lang.Object")
                    || site(class.annotations, SERVICE).is_none()
                    || primary.name.rsplit_once('.').is_some_and(|(pkg, _)| {
                        !class
                            .name
                            .strip_prefix(pkg)
                            .is_some_and(|s| s.starts_with('.'))
                    })
                    || method.modifiers & (1 | 2 | 8 | 16 | 1024) != 1
                    || !method.interceptors.contains(&annotation.name)
                {
                    return Err(at(
                        annotation,
                        "translated advice requires a public overridable instance method on a scanned concrete @Service",
                    ));
                }
                if tx.is_some() && cached.is_some() {
                    return Err(at(
                        annotation,
                        "translated method may use transaction or cache advice, not both",
                    ));
                }
                let behavior = if tx.is_some() {
                    if !class.interfaces.is_empty() {
                        plan.interface_proxy.get_or_insert(*annotation);
                    }
                    if repositories.is_empty() {
                        return Err(at(
                            annotation,
                            "translated @Transactional requires the Boot JPA transaction store",
                        ));
                    }
                    transaction(annotation)?
                } else {
                    if enable.is_none() || method.id.descriptor != "(J)I" {
                        return Err(at(
                            annotation,
                            "translated @Cacheable requires @EnableCaching and a single long key returning int",
                        ));
                    }
                    cache(annotation)?
                };
                plan.add(method.id, annotation, behavior);
                plan.proxied.insert(class.name);
            }
        }
        Ok(plan)
    }

    fn add(&mut self, method: MemberId<'static>, annotation: &AnnotationSite, behavior: Behavior) {
        self.sites.insert((annotation.target, annotation.name));
        self.methods.push((method, behavior));
    }

    pub(super) fn handles(&self, site: &AnnotationSite) -> bool {
        self.sites.contains(&(site.target, site.name))
    }
    pub(super) fn has_cache(&self) -> bool {
        self.enable.is_some()
    }
    pub(super) fn is_empty(&self) -> bool {
        self.methods.is_empty()
    }
    pub(super) fn proxies(&self, class: &str) -> bool {
        self.proxied.contains(class)
    }

    pub(super) fn validate(
        &self,
        env: &StandardEnvironment,
        jcache: bool,
        caffeine: bool,
    ) -> Result<Option<Vec<String>>, String> {
        if let Some(annotation) = &self.interface_proxy {
            let class_proxy = env
                .get_property_or("spring.aop.proxy-target-class", "true")
                .map_err(|error| at(annotation, &error.to_string()))?;
            if !class_proxy.eq_ignore_ascii_case("true") {
                return Err(at(
                    annotation,
                    "translated transactional services with interfaces require Boot class proxies",
                ));
            }
        }
        let Some(enable) = &self.enable else {
            return Ok(None);
        };
        let mode = env
            .get_property_or(
                "spring.cache.type",
                if jcache {
                    "jcache"
                } else if caffeine {
                    "caffeine"
                } else {
                    "simple"
                },
            )
            .map_err(|e| at(enable, &e.to_string()))?;
        let mode = mode.to_ascii_lowercase();
        if !matches!(mode.as_str(), "simple" | "caffeine" | "jcache")
            || (mode == "jcache" && !jcache)
            || (mode == "caffeine" && !caffeine)
            || [
                "spring.cache.jcache.config",
                "spring.cache.jcache.provider",
                "spring.cache.caffeine.spec",
            ]
            .into_iter()
            .any(|key| env.contains_property(key))
        {
            return Err(at(
                enable,
                "translated caching supports simple, default Caffeine or the default Caffeine JCache provider",
            ));
        }
        let names = env
            .get_property_vec::<String>("spring.cache.cache-names")
            .map_err(|e| at(enable, &e.to_string()))?;
        if mode == "jcache" {
            let names: Vec<_> = names
                .unwrap_or_default()
                .into_iter()
                .map(|name| name.trim().to_owned())
                .collect();
            if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
                return Err(at(enable, "duplicate names in spring.cache.cache-names"));
            }
            return Ok(Some(names));
        }
        if let Some(names) = names {
            for (_, method) in &self.methods {
                if let Behavior::Cache { name } = method
                    && !names.iter().any(|configured| configured.trim() == *name)
                {
                    return Err(at(
                        enable,
                        &format!("translated cache {name} is absent from spring.cache.cache-names"),
                    ));
                }
            }
        }
        Ok(None)
    }

    pub(super) fn install(
        &self,
        heap: &mut Heap,
        manager: Option<Arc<dyn CacheManager>>,
    ) -> JavaResult<()> {
        if self.is_empty() {
            return Ok(());
        }
        let state = State {
            methods: self.methods.clone(),
            manager,
            transactional: false,
            pending: Vec::new(),
        };
        let reference = heap.object("ultrafast.boot.Advice", &[]);
        // Java references in this state (including published cache values)
        // are owned by RootedValue handles, not hidden raw Values.
        heap.set_native_leaf(reference, state)?;
        heap.set_static(STATE, reference);
        heap.register_proxy_interceptor(TRANSACTIONAL, transactional);
        heap.register_proxy_interceptor(CACHEABLE, cached);
        Ok(())
    }
}

struct State {
    methods: Vec<(MemberId<'static>, Behavior)>,
    manager: Option<Arc<dyn CacheManager>>,
    transactional: bool,
    pending: Vec<(Arc<dyn Cache>, String, RootedValue)>,
}

fn state(heap: &mut Heap) -> JavaResult<&mut State> {
    let reference = heap.get_static(STATE)?;
    heap.native_mut(reference)
}

fn behavior(
    heap: &mut Heap,
    method: MemberId<'static>,
    matches: impl Fn(&Behavior) -> bool,
) -> JavaResult<Behavior> {
    let value = state(heap)?
        .methods
        .iter()
        .find(|(id, option)| *id == method && matches(option))
        .map(|(_, option)| *option);
    value.ok_or_else(|| heap.throw("java.lang.IllegalStateException"))
}

fn transactional(
    heap: &mut Heap,
    method: MemberId<'static>,
    receiver: Value,
    args: &[Value],
    proceed: &mut Proceed<'_>,
) -> JavaResult {
    let Behavior::Transaction { read_only } =
        behavior(heap, method, |b| matches!(b, Behavior::Transaction { .. }))?
    else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let owns_transaction = repository::begin(heap, read_only)?;
    if owns_transaction {
        state(heap)?.transactional = true;
    }
    let result = proceed(heap, receiver, args);
    let rollback = match result {
        Err(thrown) => {
            heap.is_instance(thrown.0, "java.lang.RuntimeException")
                || heap.is_instance(thrown.0, "java.lang.Error")
        }
        Ok(_) => false,
    };
    if rollback {
        repository::rollback_only(heap)?;
    }
    if !owns_transaction {
        return result;
    }
    let unexpected_rollback = !rollback && repository::is_rollback_only(heap)?;
    let commit = !rollback && !unexpected_rollback;
    let outcome = repository::finish(heap, commit);
    let state = state(heap)?;
    state.transactional = false;
    let pending = std::mem::take(&mut state.pending);
    outcome?;
    if unexpected_rollback {
        return Err(heap.throw_with_message(
            "org.springframework.transaction.UnexpectedRollbackException",
            "Transaction silently rolled back because it has been marked as rollback-only",
        ));
    }
    if commit {
        for (cache, key, value) in pending {
            cache.put(&key, Arc::new(value)).map_err(|e| {
                heap.throw_with_message("java.lang.IllegalStateException", &e.to_string())
            })?;
        }
    }
    result
}

fn cached(
    heap: &mut Heap,
    method: MemberId<'static>,
    receiver: Value,
    args: &[Value],
    proceed: &mut Proceed<'_>,
) -> JavaResult {
    let Behavior::Cache { name } = behavior(heap, method, |b| matches!(b, Behavior::Cache { .. }))?
    else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let key = match (method.descriptor, args) {
        ("(J)I", [Value::Long(key)]) => key.to_string(),
        (ALL, []) => "simple:empty".into(),
        (PAGE, [pageable]) => ultrafast_data_host::cache_key(heap, *pageable)?,
        _ => return Err(heap.throw("java.lang.VerifyError")),
    };
    let cache = state(heap)?
        .manager
        .as_ref()
        .and_then(|manager| manager.get_cache(name))
        .ok_or_else(|| {
            heap.throw_with_message(
                "java.lang.IllegalArgumentException",
                &format!("Cannot find cache named '{name}'"),
            )
        })?;
    if let Some(value) = cache.get(&key) {
        return value
            .downcast::<RootedValue>()
            .map(|value| value.value())
            .map_err(|_| heap.throw("java.lang.ClassCastException"));
    }
    let value = proceed(heap, receiver, args)?;
    if !matches!(
        (method.descriptor, value),
        ("(J)I", Value::Int(_)) | (ALL | PAGE, Value::Ref(_))
    ) {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    let rooted = heap.root(value)?;
    let state = state(heap)?;
    if state.transactional {
        state.pending.push((cache, key, rooted));
    } else {
        cache.put(&key, Arc::new(rooted)).map_err(|e| {
            heap.throw_with_message("java.lang.IllegalStateException", &e.to_string())
        })?;
    }
    Ok(value)
}
