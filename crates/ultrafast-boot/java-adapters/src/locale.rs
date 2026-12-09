//! Plan and mount Spring MVC's locale-related singleton callbacks.

use std::collections::{BTreeMap, BTreeSet};
use ultrafast_boot::unsupported;
use ultrafast_spring_adapters::mvc_locale::{self, LocaleInterceptors};
use ultrafast_translate::runtime::{
    AppMetadata, ClassMetadata, Heap, JavaResult, MemberId, Origin, Value,
};

#[derive(Default)]
pub(super) struct Plan {
    resolver: bool,
    callbacks: Vec<(String, MemberId<'static>)>,
}

pub(super) fn inherits(metadata: &AppMetadata, class: &ClassMetadata, target: &str) -> bool {
    let mut pending: Vec<_> = class
        .interfaces
        .iter()
        .copied()
        .chain(class.superclass)
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if name == target {
            return true;
        }
        if seen.insert(name)
            && let Some(parent) = metadata.classes.iter().find(|class| class.name == name)
        {
            pending.extend(parent.interfaces.iter().copied().chain(parent.superclass));
        }
    }
    false
}

impl Plan {
    pub fn new<'a>(
        metadata: &AppMetadata,
        beans: impl Iterator<Item = (&'a str, &'static ClassMetadata)>,
        resolver: bool,
    ) -> Result<Self, String> {
        let mut callbacks = Vec::new();
        for (name, class) in beans {
            if !inherits(metadata, class, mvc_locale::CONFIGURER) {
                continue;
            }
            let Origin::Source { file, line } = class.origin else {
                continue;
            };
            if !class.interfaces.contains(&mvc_locale::CONFIGURER)
                || class
                    .superclass
                    .is_some_and(|name| name != "java.lang.Object")
                || inherits(metadata, class, "org.springframework.core.Ordered")
                || class.annotations.iter().any(|a| {
                    matches!(
                        a.name,
                        "org.springframework.core.annotation.Order" | "jakarta.annotation.Priority"
                    )
                })
            {
                return Err(unsupported(
                    "UF0100",
                    "inherited or ordered translated WebMvcConfigurer",
                    file,
                    line,
                ));
            }
            // The CORS plan independently validates this direct, CORS-only configurer.
            if super::cors::callback(class).is_some() {
                continue;
            }
            if let Some(callback) = mvc_locale::configurer_callback(class)? {
                if !resolver || !callbacks.is_empty() {
                    return Err(unsupported(
                        "UF0100",
                        "translated addInterceptors requires one configurer and a named SessionLocaleResolver",
                        file,
                        line,
                    ));
                }
                callbacks.push((name.to_owned(), callback));
            }
        }
        Ok(Self {
            resolver,
            callbacks,
        })
    }

    pub fn install(
        self,
        heap: &mut Heap,
        beans: &BTreeMap<String, Value>,
    ) -> JavaResult<Option<LocaleInterceptors>> {
        if !self.resolver && self.callbacks.is_empty() {
            return Ok(None);
        }
        let resolver = self.resolver.then(|| beans["localeResolver"]);
        let callbacks = self
            .callbacks
            .iter()
            .map(|(name, callback)| (beans[name], *callback))
            .collect::<Vec<_>>();
        LocaleInterceptors::configure(heap, resolver, &callbacks).map(Some)
    }
}
