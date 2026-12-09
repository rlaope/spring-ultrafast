//! Actuator cache descriptors and clear operations over live Boot CacheManagers.
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use ultrafast_context_support::{Cache, CacheManager};
use ultrafast_webmvc::{Reply, Request, web::HttpMethod};

#[derive(Default)]
pub(super) struct Caches(pub BTreeMap<String, Arc<dyn CacheManager>>);

impl Caches {
    pub fn respond(&self, request: &Request) -> Reply {
        let wanted = request.path_variable("cache");
        let manager = request.param("cacheManager");
        let entries: Vec<_> = self
            .0
            .iter()
            .filter(|(name, _)| manager.is_none_or(|wanted| name.as_str() == wanted))
            .flat_map(|(manager, source)| {
                source
                    .get_cache_names()
                    .into_iter()
                    .filter(move |name| wanted.is_none_or(|wanted| name == wanted))
                    .filter_map(move |name| {
                        source.get_cache(&name).map(|cache| (manager, name, cache))
                    })
            })
            .collect();
        if wanted.is_some() && entries.is_empty() {
            return super::not_found();
        }
        if wanted.is_some() && entries.len() != 1 {
            return Reply::empty().with_status(400u16);
        }
        if *request.method() == HttpMethod::DELETE {
            for (_, _, cache) in entries {
                cache.clear();
            }
            return Reply::empty().with_status(204u16);
        }
        let target = |cache: &dyn Cache| cache.target_type();
        if wanted.is_some() {
            let (manager, name, cache) = &entries[0];
            return super::json_response(
                request,
                json!({"cacheManager": manager, "name": name, "target": target(cache.as_ref())}),
            );
        }
        let mut managers = BTreeMap::<&str, BTreeMap<String, Value>>::new();
        for (manager, name, cache) in entries {
            managers
                .entry(manager.as_str())
                .or_default()
                .insert(name, json!({"target": target(cache.as_ref())}));
        }
        let stores: BTreeMap<_, _> = managers
            .into_iter()
            .map(|(name, caches)| (name, json!({"caches": caches})))
            .collect();
        super::json_response(request, json!({"cacheManagers": stores}))
    }
}
