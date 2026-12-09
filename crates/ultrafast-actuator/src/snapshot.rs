use crate::{ConfigurationPropertiesMetadata, InfoContributor};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use ultrafast_context::{ApplicationContext, EnvError, StandardEnvironment, core::BoxError};
use ultrafast_jdbc::DataSource;
use ultrafast_webmvc::{Dispatcher, dispatcher::Mapping};

const MASK: &str = "******";

#[derive(Default)]
pub(crate) struct Snapshot {
    pub beans: Value,
    pub mappings: Value,
    pub info: Map<String, Value>,
    pub sources: Vec<(String, Arc<DataSource>)>,
    app: String,
    configprops: Map<String, Value>,
}

impl Snapshot {
    pub fn capture(
        ctx: &ApplicationContext,
        dispatcher: &Dispatcher,
        management: Option<&Dispatcher>,
    ) -> Result<Self, BoxError> {
        let env = ctx.get_environment();
        let app = env.get_property_or("spring.application.name", "application")?;
        let factory = ctx.bean_factory();
        let mut beans = Map::new();
        let mut configprops = Map::new();
        for name in factory.get_bean_definition_names() {
            let bean = factory.get_bean_definition(&name)?;
            beans.insert(name.clone(), json!({"aliases":bean.aliases,"scope":bean.scope,"type":bean.bean_type.name(),"dependencies":bean.depends_on}));
            if let Some(props) = bean.extension::<ConfigurationPropertiesMetadata>() {
                let properties: Map<_, _> = props
                    .properties
                    .iter()
                    .map(|key| (key.clone(), json!(MASK)))
                    .collect();
                let inputs: Map<_, _> = props
                    .properties
                    .iter()
                    .filter(|key| env.contains_property(&format!("{}.{key}", props.prefix)))
                    .map(|key| (key.clone(), json!({"value":MASK})))
                    .collect();
                configprops.insert(
                    name,
                    json!({"prefix":props.prefix,"properties":properties,"inputs":inputs}),
                );
            }
        }
        let beans = json!({"contexts":{(&app):{"beans":beans}}});
        let mappings = mappings(&app, dispatcher, management);
        let mut info = Map::new();
        for (_, contributor) in ctx.get_beans_of_type::<dyn InfoContributor>()? {
            contributor.contribute(&mut info);
        }
        let sources = ctx.get_beans_of_type::<DataSource>()?.into_iter().collect();
        Ok(Self {
            beans,
            mappings,
            info,
            sources,
            app,
            configprops,
        })
    }

    pub fn configprops(&self, prefix: Option<&str>) -> Value {
        let beans: Map<_, _> = self
            .configprops
            .iter()
            .filter(|(_, props)| prefix.is_none_or(|prefix| props["prefix"] == prefix))
            .map(|(name, props)| (name.clone(), props.clone()))
            .collect();
        json!({"contexts":{(&self.app):{"beans":beans}}})
    }
}

fn mappings(app: &str, dispatcher: &Dispatcher, management: Option<&Dispatcher>) -> Value {
    let contexts_for = |dispatcher: &Dispatcher| {
        json!({"mappings": {
            "dispatcherServlets":{"dispatcherServlet":dispatcher.mappings().iter().map(mapping).collect::<Vec<_>>()},
            "servletFilters":[],
            "servlets":[{"mappings":["/"],"name":"dispatcherServlet","className":"ultrafast_webmvc::Dispatcher"}]
        }})
    };
    let mut contexts = Map::from_iter([(app.to_owned(), contexts_for(dispatcher))]);
    if let Some(management) = management {
        let mut desc = contexts_for(management);
        desc["parentId"] = app.into();
        contexts.insert(format!("{app}:management"), desc);
    }
    json!({"contexts":contexts})
}

fn mapping(route: &Mapping) -> Value {
    let condition = &route.info;
    let expression = |name: &str, value: Option<&str>, negated: bool| {
        let mut entry = json!({"name":name,"negated":negated});
        if value.is_some() {
            entry["value"] = MASK.into();
        }
        entry
    };
    let methods: Vec<_> = condition
        .methods
        .get_methods()
        .iter()
        .map(|m| m.name())
        .collect();
    let paths = condition.patterns.get_pattern_values();
    let predicate = format!("{{{} [{}]}}", methods.join(","), paths.join(", "));
    json!({"handler":route.handler.name,"predicate":predicate,"details":{
        "requestMappingConditions":{
            "patterns":condition.patterns.get_pattern_values(),
            "methods":condition.methods.get_methods().iter().map(|m| m.name()).collect::<Vec<_>>(),
            "params":condition.params.get_expressions().iter().map(|e| expression(e.get_name(),e.get_value(),e.is_negated())).collect::<Vec<_>>(),
            "headers":condition.headers.get_expressions().iter().map(|e| expression(e.get_name(),e.get_value(),e.is_negated())).collect::<Vec<_>>(),
            "consumes":condition.consumes.get_expressions().iter().map(|e| json!({"mediaType":e.get_media_type().to_string(),"negated":e.is_negated()})).collect::<Vec<_>>(),
            "produces":condition.produces.get_expressions().iter().map(|e| json!({"mediaType":e.get_media_type().to_string(),"negated":e.is_negated()})).collect::<Vec<_>>(),
        }
    }})
}

pub(crate) fn environment(
    env: &StandardEnvironment,
    name: Option<&str>,
) -> Result<Option<Value>, EnvError> {
    let mut source_name = None;
    let mut sources = Vec::new();
    for source in env.property_sources().iter() {
        if let Some(name) = name {
            let mut entry = json!({"name":source.name()});
            if source.contains_property(name) {
                source_name.get_or_insert_with(|| source.name().to_owned());
                entry["property"] = json!({"value":MASK});
            }
            sources.push(entry);
        } else {
            let properties: Map<_, _> = source
                .property_names()
                .unwrap_or_default()
                .into_iter()
                .map(|key| (key, json!({"value":MASK})))
                .collect();
            sources.push(json!({"name":source.name(),"properties":properties}));
        }
    }
    let mut result = json!({"activeProfiles":env.get_active_profiles()?,"defaultProfiles":env.get_default_profiles()?,"propertySources":sources});
    if name.is_some() {
        let Some(source) = source_name else {
            return Ok(None);
        };
        result["property"] = json!({"source":source,"value":MASK});
    }
    Ok(Some(result))
}
