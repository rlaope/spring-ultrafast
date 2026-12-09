//! Boot's selected Jackson settings applied to the MVC JSON converter.
use crate::{AutoConfiguration, BeanSelector, BootError, Condition, Plan};
use std::sync::Arc;
use ultrafast_context::{BeanDefinition, BeansError, StandardEnvironment};
use ultrafast_web::{
    MediaType,
    codec::{BodyKind, CodecError, DeserializeSink, HttpMessageCodec, JsonCodec},
};

#[derive(Debug)]
pub struct JacksonCodec {
    pretty: bool,
    include_null: bool,
}

impl JacksonCodec {
    pub fn from_environment(env: &StandardEnvironment) -> Result<Self, BootError> {
        let recognized = ["serialization.indentoutput", "defaultpropertyinclusion"];
        for key in env.property_names() {
            let normalized = key.to_ascii_lowercase().replace(['-', '_'], "");
            if normalized
                .strip_prefix("spring.jackson.")
                .is_some_and(|key| !recognized.contains(&key))
            {
                return Err(BootError::Config(format!(
                    "unsupported Jackson option {key}"
                )));
            }
        }
        let include_null = match env
            .get_property_or("spring.jackson.default-property-inclusion", "always")?
            .to_ascii_lowercase()
            .as_str()
        {
            "always" | "use-defaults" | "use_defaults" => true,
            "non-null" | "non_null" => false,
            _ => {
                return Err(BootError::Config(
                    "unsupported Jackson default-property-inclusion".into(),
                ));
            }
        };
        Ok(Self {
            pretty: env.get_property_as_or("spring.jackson.serialization.indent-output", false)?,
            include_null,
        })
    }
}

impl HttpMessageCodec for JacksonCodec {
    fn supported_media_types(&self) -> Vec<MediaType> {
        JsonCodec.supported_media_types()
    }
    fn reads(&self, kind: BodyKind) -> bool {
        JsonCodec.reads(kind)
    }
    fn writes(&self, kind: BodyKind) -> bool {
        JsonCodec.writes(kind)
    }
    fn write(
        &self,
        value: &dyn erased_serde::Serialize,
        media: &MediaType,
    ) -> Result<Vec<u8>, CodecError> {
        if self.include_null && !self.pretty {
            return JsonCodec.write(value, media);
        }
        if self.include_null {
            return serde_json::to_vec_pretty(value)
                .map_err(|e| CodecError::NotWritable(e.to_string()));
        }
        let mut value =
            serde_json::to_value(value).map_err(|e| CodecError::NotWritable(e.to_string()))?;
        non_null(&mut value);
        let encoded = if self.pretty {
            serde_json::to_vec_pretty(&value)
        } else {
            serde_json::to_vec(&value)
        };
        encoded.map_err(|e| CodecError::NotWritable(e.to_string()))
    }
    fn read(
        &self,
        body: &[u8],
        content_type: Option<&MediaType>,
        sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError> {
        JsonCodec.read(body, content_type, sink)
    }
}

fn non_null(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.retain(|_, v| !v.is_null());
            map.values_mut().for_each(non_null);
        }
        serde_json::Value::Array(seq) => seq.iter_mut().for_each(non_null),
        _ => {}
    }
}

pub fn register(plan: Plan) -> Plan {
    plan.configuration(
        AutoConfiguration::new(
            "org.springframework.boot.jackson.autoconfigure.JacksonAutoConfiguration",
            || {
                vec![
                    BeanDefinition::builder::<JacksonCodec>("jacksonJsonHttpMessageConverter")
                        .factory(|bf| {
                            let env = bf.inject::<StandardEnvironment>(None, None)?;
                            JacksonCodec::from_environment(&env)
                                .map(Arc::new)
                                .map_err(|e| BeansError::User(Box::new(e)))
                        })
                        .provides::<dyn HttpMessageCodec>(|codec| codec)
                        .build(),
                ]
            },
        )
        .validate_at_build(|env| JacksonCodec::from_environment(env).map(|_| ()))
        .when(Condition::MissingBeans(vec![
            BeanSelector::of::<JacksonCodec>(),
            BeanSelector::Name("jacksonJsonHttpMessageConverter".into()),
        ])),
    )
}
