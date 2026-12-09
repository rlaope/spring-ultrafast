use crate::InfoContributor;
use serde_json::{Map, Value};
use ultrafast_context::{BeanDefinition, core::env::parse_properties};

struct ResourceInfo(Map<String, Value>);
impl InfoContributor for ResourceInfo {
    fn contribute(&self, details: &mut Map<String, Value>) {
        details.extend(self.0.clone());
    }
}

/// Register the standard `META-INF/build-info.properties` and `git.properties`
/// info contributors from resources selected by the application build.
/// Git's default simple mode never publishes user identities or remote URLs.
pub fn info_resources(build: Option<&str>, git: Option<&str>) -> BeanDefinition {
    let mut metadata = Map::new();
    if let Some(build) = build {
        for (key, value) in parse_properties(build) {
            if key.starts_with("build.") {
                insert(&mut metadata, &key, &value);
            }
        }
    }
    if let Some(git) = git {
        for (key, value) in parse_properties(git) {
            match key.as_str() {
                "git.branch" | "git.commit.time" => insert(&mut metadata, &key, &value),
                "git.commit.id.abbrev" => insert(&mut metadata, "git.commit.id", &value),
                _ => {}
            }
        }
    }
    BeanDefinition::builder::<ResourceInfo>("actuatorResourceInfo")
        .factory(move |_| Ok(std::sync::Arc::new(ResourceInfo(metadata.clone()))))
        .provides::<dyn InfoContributor>(|bean| bean)
        .build()
}

fn insert(map: &mut Map<String, Value>, path: &str, value: &str) {
    let Some((key, tail)) = path.split_once('.') else {
        let value = if path == "time" {
            chrono::DateTime::parse_from_rfc3339(value).map_or_else(
                |_| value.to_owned(),
                |time| {
                    time.to_utc()
                        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
                },
            )
        } else {
            value.to_owned()
        };
        map.insert(path.to_owned(), value.into());
        return;
    };
    if let Value::Object(nested) = map.entry(key).or_insert_with(|| Value::Object(Map::new())) {
        insert(nested, tail, value);
    }
}
