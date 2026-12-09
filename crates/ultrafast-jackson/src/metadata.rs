use std::collections::{BTreeMap, BTreeSet};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, Heap, JavaResult, MemberId,
    MethodMetadata, Origin, Retention,
};

const CREATOR: &str = "com.fasterxml.jackson.annotation.JsonCreator";
const PROPERTY: &str = "com.fasterxml.jackson.annotation.JsonProperty";
const INFO: &str = "com.fasterxml.jackson.annotation.JsonTypeInfo";
const NAME: &str = "com.fasterxml.jackson.annotation.JsonTypeName";
pub(crate) const ID: &str = "com.fasterxml.jackson.annotation.JsonTypeInfo.Id";
pub(crate) const AS: &str = "com.fasterxml.jackson.annotation.JsonTypeInfo.As";
const PUBLIC: u16 = 0x0001;
const STATIC: u16 = 0x0008;
const FINAL: u16 = 0x0010;
const BRIDGE: u16 = 0x0040;
const ABSTRACT: u16 = 0x0400;
const STRING: &str = "Ljava/lang/String;";

#[derive(Debug)]
pub struct ReadPlan {
    pub(crate) class: &'static str,
    pub(crate) wrapper: Option<&'static str>,
    pub(crate) creator: ReadCreator,
}

#[derive(Debug)]
pub(crate) enum ReadCreator {
    Properties(&'static str, Vec<(&'static str, Target)>),
    String(&'static str),
}

#[derive(Debug)]
pub struct WritePlan {
    pub(crate) class: &'static str,
    pub(crate) wrapper: Option<&'static str>,
    pub(crate) properties: Vec<(String, MemberId<'static>, Target)>,
}

#[derive(Debug)]
pub(crate) enum Target {
    String,
    Scalar(&'static str),
    Zoned,
    Collection(&'static str, Box<Self>),
    Object(String),
}

impl Target {
    fn new(desc: &'static str, signature: Option<&'static str>) -> Result<Self, String> {
        match desc {
            STRING => Ok(Self::String),
            "I"
            | "J"
            | "Z"
            | "Ljava/lang/Integer;"
            | "Ljava/lang/Long;"
            | "Ljava/lang/Boolean;" => Ok(Self::Scalar(desc)),
            "Ljava/time/ZonedDateTime;" => Ok(Self::Zoned),
            "Ljava/util/List;" | "Ljava/util/Set;" => {
                let item = signature
                    .and_then(|s| s.strip_prefix(desc.trim_end_matches(';')))
                    .and_then(|s| s.strip_prefix('<'))
                    .and_then(|s| s.strip_suffix(">;"))
                    .ok_or_else(|| format!("{desc} needs a concrete JSON element type"))?;
                Ok(Self::Collection(desc, Box::new(Self::new(item, None)?)))
            }
            _ => desc
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .filter(|s| !s.contains(['<', '>', ';']) && !s.starts_with("java/"))
                .map(|s| Self::Object(s.replace('/', ".")))
                .ok_or_else(|| format!("unsupported JSON descriptor {desc}")),
        }
    }
}

fn annotation_at<'a>(sites: &'a [AnnotationSite], name: &str) -> Option<&'a AnnotationSite> {
    sites
        .iter()
        .find(|site| site.retention == Retention::Runtime && site.name == name)
}

fn argument(site: &AnnotationSite, name: &str) -> Option<AnnotationValue> {
    site.arguments
        .iter()
        .find_map(|(key, value)| (*key == name).then_some(*value))
}

fn named(site: &AnnotationSite) -> Result<&'static str, String> {
    match argument(site, "value") {
        Some(AnnotationValue::Constant("STRING", name)) if !name.is_empty() => Ok(name),
        _ => Err(format!("{} needs an explicit nonempty name", site.name)),
    }
}

fn enum_is(value: &str, ty: &str, name: &str) -> bool {
    value
        .rsplit_once('#')
        .is_some_and(|(class, constant)| class == ty && constant == name)
}

fn options(site: &AnnotationSite) -> Result<(), String> {
    let default =
        |value, ty: &str| matches!(value, AnnotationValue::Enum(id) if enum_is(id, ty, "DEFAULT"));
    for &(key, value) in site.arguments {
        let supported = match (site.name, key, value) {
            (NAME | PROPERTY, "value", _) => named(site).is_ok(),
            (CREATOR, "mode", AnnotationValue::Enum(id)) => {
                default(value, "com.fasterxml.jackson.annotation.JsonCreator.Mode")
                    || enum_is(
                        id,
                        "com.fasterxml.jackson.annotation.JsonCreator.Mode",
                        "PROPERTIES",
                    )
            }
            (INFO, "include", AnnotationValue::Enum(id)) => enum_is(id, AS, "WRAPPER_OBJECT"),
            (INFO, "use", AnnotationValue::Enum(id)) => enum_is(id, ID, "NAME"),
            (INFO, "defaultImpl", AnnotationValue::Class(INFO)) => true,
            (INFO, "visible", AnnotationValue::Constant("BOOLEAN", "false")) => true,
            (
                INFO | PROPERTY,
                "property" | "namespace" | "defaultValue",
                AnnotationValue::Constant("STRING", ""),
            ) => true,
            (INFO | PROPERTY, "requireTypeIdForSubtypes" | "isRequired", _) => {
                default(value, "com.fasterxml.jackson.annotation.OptBoolean")
            }
            (PROPERTY, "access", AnnotationValue::Enum(id)) => enum_is(
                id,
                "com.fasterxml.jackson.annotation.JsonProperty.Access",
                "AUTO",
            ),
            (PROPERTY, "required", AnnotationValue::Constant("BOOLEAN", "false")) => true,
            (PROPERTY, "index", AnnotationValue::Constant("INT", "-1")) => true,
            _ => false,
        };
        if !supported {
            return Err(format!("{}.{}={value:?}", site.name, key));
        }
    }
    Ok(())
}

fn class<'a>(metadata: &'a AppMetadata, target: &str) -> Result<&'a ClassMetadata, String> {
    metadata
        .classes
        .iter()
        .find(|c| {
            (c.name == target || c.binary_name == target)
                && matches!(c.origin, Origin::Source { .. })
        })
        .ok_or_else(|| format!("JSON type {target} is not a translated Java class"))
}

fn wrapper(owner: &ClassMetadata) -> Result<Option<&'static str>, String> {
    let typing = annotation_at(owner.annotations, INFO);
    let name = annotation_at(owner.annotations, NAME);
    match (typing, name) {
        (None, None) => Ok(None),
        (Some(typing), Some(name)) => {
            options(typing)?;
            options(name)?;
            Ok(Some(named(name)?))
        }
        _ => Err(format!(
            "{} requires both @JsonTypeInfo and @JsonTypeName",
            owner.name
        )),
    }
}

fn canonical(owner: &ClassMetadata) -> Result<&MethodMetadata, String> {
    let fields = owner
        .fields
        .iter()
        .filter(|f| f.modifiers & (STATIC | FINAL) == FINAL);
    let descriptor = format!("({})V", fields.map(|f| f.id.descriptor).collect::<String>());
    owner
        .methods
        .iter()
        .find(|m| m.id.name == "<init>" && m.id.descriptor == descriptor)
        .ok_or_else(|| {
            format!(
                "record {} has no canonical constructor metadata",
                owner.name
            )
        })
}

impl ReadPlan {
    /// Build a read plan from the attributed declarations, not from reflection or a JSON DTO copy.
    pub fn for_class(metadata: &AppMetadata, target: &str) -> Result<Self, String> {
        let owner = class(metadata, target)?;
        if owner.modifiers & ABSTRACT != 0
            || owner.enclosing.is_some()
            || !owner.captures.is_empty()
        {
            return Err(format!(
                "JSON type {target} is not a concrete standalone DTO"
            ));
        }
        let wrapper = wrapper(owner)?;
        let record = owner.superclass == Some("java.lang.Record");
        let mut marked = owner
            .methods
            .iter()
            .filter_map(|m| annotation_at(m.annotations, CREATOR).map(|site| (m, site)));
        let explicit = marked.next();
        if marked.next().is_some() {
            return Err(format!("multiple @JsonCreator declarations on {target}"));
        }
        let constructor = if let Some((method, site)) = explicit {
            options(site)?;
            if method.id.name != "<init>" {
                return Err(format!("{target} @JsonCreator must be a constructor"));
            }
            method
        } else if record {
            canonical(owner)?
        } else if let Some(method) = owner.methods.iter().find(|m| {
            m.id.name == "<init>"
                && m.id.descriptor == "(Ljava/lang/String;)V"
                && m.modifiers & PUBLIC != 0
        }) {
            if wrapper.is_none() {
                return Ok(Self {
                    class: owner.name,
                    wrapper,
                    creator: ReadCreator::String(method.id.descriptor),
                });
            }
            return Err(format!("wrapped delegating creator on {target}"));
        } else {
            return Err(format!(
                "{target} needs a record or property-based @JsonCreator"
            ));
        };
        let mut names = BTreeSet::new();
        let mut properties = Vec::with_capacity(constructor.parameters.len());
        for p in constructor.parameters {
            let name = if let Some(site) = annotation_at(p.annotations, PROPERTY) {
                options(site)?;
                named(site)?
            } else if record {
                p.name
                    .ok_or_else(|| format!("missing canonical parameter name on {target}"))?
            } else {
                return Err(format!(
                    "{target} @JsonCreator requires @JsonProperty on each parameter"
                ));
            };
            if !names.insert(name) {
                return Err(format!("duplicate JSON property {target}.{name}"));
            }
            let signature = record
                .then(|| owner.fields.iter().find(|f| f.id.name == name))
                .flatten()
                .and_then(|f| f.generic_signature);
            properties.push((name, Target::new(p.descriptor, signature)?));
        }
        Ok(Self {
            class: owner.name,
            wrapper,
            creator: ReadCreator::Properties(constructor.id.descriptor, properties),
        })
    }
}

impl WritePlan {
    /// Match Jackson 3's record-component order and default alphabetical bean getters.
    pub fn for_class(metadata: &AppMetadata, target: &str) -> Result<Self, String> {
        let owner = class(metadata, target)?;
        let wrapper = wrapper(owner)?;
        let properties = if owner.superclass == Some("java.lang.Record") {
            canonical(owner)?
                .parameters
                .iter()
                .map(|p| {
                    let name = p
                        .name
                        .ok_or_else(|| format!("missing record property on {target}"))?;
                    let getter = owner
                        .methods
                        .iter()
                        .find(|m| m.id.name == name && return_type(m) == Some(p.descriptor))
                        .ok_or_else(|| format!("missing record accessor {target}.{name}"))?;
                    Ok((name.into(), getter.id, return_target(getter, p.descriptor)?))
                })
                .collect::<Result<Vec<_>, String>>()?
        } else {
            bean_getters(metadata, owner)?
        };
        Ok(Self {
            class: owner.name,
            wrapper,
            properties,
        })
    }
}

fn return_type(method: &MethodMetadata) -> Option<&'static str> {
    method
        .id
        .descriptor
        .strip_prefix("()")
        .filter(|ret| *ret != "V")
}

fn return_target(method: &MethodMetadata, desc: &'static str) -> Result<Target, String> {
    Target::new(
        desc,
        method
            .generic_signature
            .and_then(|sig| sig.strip_prefix("()")),
    )
}

fn bean_getters<'a>(
    metadata: &'a AppMetadata,
    mut owner: &'a ClassMetadata,
) -> Result<Vec<(String, MemberId<'static>, Target)>, String> {
    let mut getters = BTreeMap::new();
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(owner.name) {
            return Err(format!("cyclic JSON superclass {}", owner.name));
        }
        if owner
            .fields
            .iter()
            .any(|f| f.modifiers & (STATIC | PUBLIC) == PUBLIC)
        {
            return Err(format!(
                "public JSON fields are not supported on {}",
                owner.name
            ));
        }
        for method in owner.methods {
            if method.modifiers & (PUBLIC | STATIC | BRIDGE) != PUBLIC {
                continue;
            }
            let Some(ret) = return_type(method) else {
                continue;
            };
            let Some((name, priority)) = method
                .id
                .name
                .strip_prefix("get")
                .map(|s| (s, 1))
                .or_else(|| {
                    matches!(ret, "Z" | "Ljava/lang/Boolean;")
                        .then(|| method.id.name.strip_prefix("is").map(|s| (s, 0)))
                        .flatten()
                })
                .filter(|(name, _)| !name.is_empty())
            else {
                continue;
            };
            let mut chars = name.chars().peekable();
            let Some(first) = chars.next() else { continue };
            let name: String =
                if first.is_uppercase() && chars.peek().is_some_and(|c| c.is_uppercase()) {
                    name.into()
                } else {
                    first.to_lowercase().chain(chars).collect()
                };
            if getters
                .get(&name)
                .is_none_or(|(class, p, _, _)| *class == owner.name && *p < priority)
            {
                getters.insert(
                    name,
                    (owner.name, priority, method.id, return_target(method, ret)?),
                );
            }
        }
        match owner.superclass {
            None | Some("java.lang.Object") => break,
            Some(parent) => owner = class(metadata, parent)?,
        }
    }
    Ok(getters
        .into_iter()
        .map(|(name, (_, _, id, target))| (name, id, target))
        .collect())
}

/// Runtime mapping callback shares option validation with the static preflight.
pub fn annotation(heap: &mut Heap, site: AnnotationSite) -> JavaResult<()> {
    options(&site)
        .map_err(|message| heap.throw_with_message("java.lang.IllegalStateException", &message))
}

/// Reject linked annotations whose shape has no metadata consumer.
pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    for owner in metadata
        .classes
        .iter()
        .filter(|c| matches!(c.origin, Origin::Source { .. }))
    {
        let typing = annotation_at(owner.annotations, INFO)
            .or_else(|| annotation_at(owner.annotations, NAME));
        let creator = owner
            .methods
            .iter()
            .find_map(|m| annotation_at(m.annotations, CREATOR));
        for site in owner
            .annotations
            .iter()
            .chain(owner.fields.iter().flat_map(|f| f.annotations))
            .chain(owner.methods.iter().flat_map(|m| m.annotations))
            .chain(
                owner
                    .methods
                    .iter()
                    .flat_map(|m| m.parameters.iter())
                    .flat_map(|p| p.annotations),
            )
        {
            if site.retention != Retention::Runtime
                || !matches!(site.name, CREATOR | PROPERTY | INFO | NAME)
            {
                continue;
            }
            options(site).map_err(|message| unsupported(site, &message))?;
            let consumed = match site.name {
                INFO | NAME => site.target == owner.name,
                CREATOR => site.target.starts_with(&format!("{}#<init>(", owner.name)),
                PROPERTY => creator.is_some_and(|c| {
                    site.target.starts_with(c.target)
                        && site.target[c.target.len()..].starts_with('[')
                }),
                _ => false,
            };
            if !consumed {
                return Err(unsupported(site, "unsupported annotation target"));
            }
        }
        if let Some(site) = typing.or(creator) {
            ReadPlan::for_class(metadata, owner.name)
                .map_err(|message| unsupported(site, &message))?;
            WritePlan::for_class(metadata, owner.name)
                .map_err(|message| unsupported(site, &message))?;
        }
    }
    Ok(())
}

fn unsupported(site: &AnnotationSite, what: &str) -> String {
    use std::fmt::Write;
    let mut fqn = String::new();
    for byte in site.name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            fqn.push(char::from(byte));
        } else {
            let _ = write!(fqn, "%{byte:02X}");
        }
    }
    format!(
        "UF0001 unsupported {} ({what}) at {}:{}\nhttps://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title=UF0001%20{fqn}&fqn={fqn}&uf-code=UF0001",
        site.name, site.file, site.line
    )
}
