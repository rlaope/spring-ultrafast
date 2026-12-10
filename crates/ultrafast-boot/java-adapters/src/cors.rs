//! CORS mappings populated by translated MVC configuration beans.
use std::collections::BTreeMap;
use ultrafast_boot::{
    unsupported,
    web::mvc::web::{CorsConfiguration, PathPattern, PathPatternParser},
};
use ultrafast_translate::runtime::{
    AppMetadata, ClassMetadata, Heap, JavaResult, MemberId, Origin, Value,
};

const REGISTRY: &str = "org.springframework.web.servlet.config.annotation.CorsRegistry";
const REGISTRATION: &str = "org.springframework.web.servlet.config.annotation.CorsRegistration";
const CALLBACK: &str = "(Lorg/springframework/web/servlet/config/annotation/CorsRegistry;)V";
pub(super) type Mappings = Vec<(PathPattern, CorsConfiguration)>;

#[derive(Default)]
pub(super) struct Plan(Option<(String, MemberId<'static>)>);

pub(super) fn callback(class: &ClassMetadata) -> Option<MemberId<'static>> {
    class
        .methods
        .iter()
        .find(|m| m.id.name == "addCorsMappings" && m.id.descriptor == CALLBACK)
        .map(|m| m.id)
}

impl Plan {
    pub fn new<'a>(
        metadata: &AppMetadata,
        classes: impl Iterator<Item = (&'a str, &'static ClassMetadata)>,
    ) -> Result<Self, String> {
        let interface = ultrafast_spring_adapters::mvc_locale::CONFIGURER;
        let mut result = None;
        for (bean, class) in classes {
            let Some(method) = callback(class) else {
                continue;
            };
            if !super::locale::inherits(metadata, class, interface) {
                continue;
            }
            let Origin::Source { file, line } = class.origin else {
                continue;
            };
            if result.is_some()
                || !class.interfaces.contains(&interface)
                || class
                    .superclass
                    .is_some_and(|parent| parent != "java.lang.Object")
                || super::locale::inherits(metadata, class, "org.springframework.core.Ordered")
                || class.methods.iter().any(|m| {
                    m.modifiers & 0x0009 == 0x0001 && m.id.name != "<init>" && m.id != method
                })
            {
                return Err(unsupported(
                    "UF0100",
                    "translated CORS requires one direct addCorsMappings-only WebMvcConfigurer",
                    file,
                    line,
                ));
            }
            result = Some((bean.to_owned(), method));
        }
        Ok(Self(result))
    }

    pub fn install(self, heap: &mut Heap, beans: &BTreeMap<String, Value>) -> JavaResult<Mappings> {
        let Some((bean, method)) = self.0 else {
            return Ok(Vec::new());
        };
        types(heap);
        let registry = heap.object(REGISTRY, &[]);
        heap.set_native_traced(registry, Vec::<(String, Value)>::new(), |entries, visit| {
            entries.iter().map(|entry| entry.1).for_each(visit);
        })?;
        heap.app_invoke(method, Some(beans[&bean]), &[registry])?;
        let entries = std::mem::take(heap.native_mut::<Vec<(String, Value)>>(registry)?);
        let parser = PathPatternParser::default();
        entries
            .into_iter()
            .map(|(path, registration)| {
                let config = heap.native_mut::<CorsConfiguration>(registration)?.clone();
                config.validate_allow_credentials().map_err(|error| {
                    heap.throw_with_message("java.lang.IllegalArgumentException", &error)
                })?;
                let pattern = parser.parse(&path).map_err(|error| {
                    heap.throw_with_message(
                        "java.lang.IllegalArgumentException",
                        &error.to_string(),
                    )
                })?;
                Ok((pattern, config))
            })
            .collect()
    }
}

pub fn types(heap: &mut Heap) {
    heap.set_parents(REGISTRY, &["java.lang.Object"]);
    heap.set_parents(REGISTRATION, &["java.lang.Object"]);
}

pub fn add_mapping(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [path] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let path = super::views::string(heap, path)?;
    let registration = heap.object(REGISTRATION, &[]);
    // The CORS configuration holds owned patterns, methods and flags.
    heap.set_native_leaf(
        registration,
        CorsConfiguration::new().apply_permit_default_values(),
    )?;
    let entries = heap.native_mut::<Vec<(String, Value)>>(receiver)?;
    if let Some((_, prior)) = entries.iter_mut().find(|(prior, _)| *prior == path) {
        *prior = registration;
    } else {
        entries.push((path, registration));
    }
    Ok(registration)
}

fn configure(
    heap: &mut Heap,
    receiver: Value,
    args: &[Value],
    set: fn(&mut CorsConfiguration, Option<Vec<&str>>),
) -> JavaResult {
    let [array] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Value::Int(len) = heap.array_length(array)? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let values = (0..len)
        .map(|i| {
            let value = heap.array_get(array, i)?;
            super::views::string(heap, value)
        })
        .collect::<JavaResult<Vec<_>>>()?;
    set(
        heap.native_mut::<CorsConfiguration>(receiver)?,
        Some(values.iter().map(String::as_str).collect()),
    );
    Ok(receiver)
}

pub fn allowed_origins(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, CorsConfiguration::set_allowed_origins)
}

pub fn allowed_methods(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, CorsConfiguration::set_allowed_methods)
}

pub fn allowed_headers(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, CorsConfiguration::set_allowed_headers)
}

pub fn allow_credentials(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Boolean(value)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<CorsConfiguration>(receiver)?
        .set_allow_credentials(Some(value));
    Ok(receiver)
}
