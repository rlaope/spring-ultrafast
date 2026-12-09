//! Output-only JAXB public-property mapping on the translated Java heap.

use std::collections::BTreeSet;
use std::fmt::Write;
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, Heap, JavaResult, MemberId,
    MethodMetadata, Origin, Retention, Value,
};

const ROOT: &str = "jakarta.xml.bind.annotation.XmlRootElement";
const ELEMENT: &str = "jakarta.xml.bind.annotation.XmlElement";
const LIST: &str = "Ljava/util/List;";

pub fn annotation(_: &mut Heap, _: AnnotationSite) -> JavaResult<()> {
    Ok(())
}

#[derive(Debug)]
struct Unsupported(AnnotationSite, String);

type Planned<T> = Result<T, Unsupported>;

impl Unsupported {
    fn diagnostic(self) -> String {
        let Self(site, detail) = self;
        let snippet = format!("{}:{}", site.file, site.line);
        let encode = |s: &str| {
            let mut out = String::new();
            for b in s.bytes() {
                if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                    out.push(char::from(b));
                } else {
                    let _ = write!(out, "%{b:02X}");
                }
            }
            out
        };
        format!(
            "UF0001 unsupported {} ({detail}) at {snippet}\nhttps://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title=UF0001%20{}&fqn={}&uf-code=UF0001&snippet={}",
            site.name,
            encode(site.name),
            encode(site.name),
            encode(&snippet),
        )
    }
}

fn site(sites: &[AnnotationSite], name: &str) -> Option<AnnotationSite> {
    sites
        .iter()
        .copied()
        .find(|a| a.name == name && a.retention == Retention::Runtime)
}

fn xml_name(tag: AnnotationSite, default: &str) -> Planned<String> {
    let mut name = default;
    for (option, value) in tag.arguments {
        match (*option, value) {
            ("name" | "namespace", AnnotationValue::Constant("STRING", "##default"))
            | ("namespace", AnnotationValue::Constant("STRING", ""))
            | ("defaultValue", AnnotationValue::Constant("STRING", "\0"))
            | ("required" | "nillable", AnnotationValue::Constant("BOOLEAN", "false")) => {}
            ("name", AnnotationValue::Constant("STRING", given)) => name = given,
            ("type", AnnotationValue::Class(ty))
                if matches!(
                    *ty,
                    "jakarta.xml.bind.annotation.XmlElement.DEFAULT"
                        | "jakarta.xml.bind.annotation.XmlElement$DEFAULT"
                ) => {}
            _ => {
                return Err(Unsupported(
                    tag,
                    format!("unsupported JAXB option {option}"),
                ));
            }
        }
    }
    if !name
        .as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        return Err(Unsupported(
            tag,
            "expected a simple unqualified XML name".into(),
        ));
    }
    Ok(name.to_owned())
}

fn decap(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if first.is_uppercase() && chars.clone().next().is_some_and(char::is_uppercase) {
        return s.to_owned();
    }
    first.to_lowercase().chain(chars).collect()
}

fn class(metadata: &AppMetadata, binary: &str) -> Option<&'static ClassMetadata> {
    metadata
        .classes
        .iter()
        .find(|c| c.binary_name == binary && matches!(c.origin, Origin::Source { .. }))
}

fn from_descriptor(metadata: &AppMetadata, desc: &str) -> Option<&'static ClassMetadata> {
    class(
        metadata,
        &desc.strip_prefix('L')?.strip_suffix(';')?.replace('/', "."),
    )
}

fn readable(method: &MethodMetadata) -> Option<(&str, &str)> {
    let suffix = method.id.name.strip_prefix("get")?;
    let desc = method.id.descriptor.strip_prefix("()")?;
    (method.modifiers & (0x0001 | 0x0008 | 0x0040) == 0x0001 && !suffix.is_empty() && desc != "V")
        .then_some((suffix, desc))
}

#[derive(Debug)]
enum Kind {
    Scalar,
    Object(Object),
}

#[derive(Debug)]
struct Property {
    site: Option<AnnotationSite>,
    name: String,
    getter: MemberId<'static>,
    repeated: bool,
    kind: Kind,
}

#[derive(Debug)]
struct Object {
    class: &'static str,
    properties: Vec<Property>,
}

/// Shape of one source-declared XML response. Building the shape does not execute Java.
#[derive(Debug)]
pub struct Plan {
    root: AnnotationSite,
    name: String,
    object: Object,
}

impl Plan {
    /// `None` means the declared return type is not a JAXB root.
    pub fn for_class(metadata: &AppMetadata, class_name: &str) -> Result<Option<Self>, String> {
        let Some(ty) = class(metadata, class_name) else {
            return Ok(None);
        };
        Self::build(metadata, ty).map_err(Unsupported::diagnostic)
    }

    fn build(metadata: &AppMetadata, ty: &ClassMetadata) -> Planned<Option<Self>> {
        let Some(tag) = site(ty.annotations, ROOT) else {
            return Ok(None);
        };
        let simple = ty.name.rsplit('.').next().unwrap_or(ty.name);
        Ok(Some(Self {
            root: tag,
            name: xml_name(tag, &decap(simple))?,
            object: object(metadata, ty, tag, &mut BTreeSet::new())?,
        }))
    }

    /// Whether this body plan consumed the exact annotation site.
    pub fn handles(&self, site: &AnnotationSite) -> bool {
        self.root == *site || self.object.handles(site)
    }

    /// Calls Java getters on the live response. A getter exception is propagated unchanged.
    pub fn marshal(&self, heap: &mut Heap, value: Value) -> JavaResult<Vec<u8>> {
        let mut output =
            String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>");
        self.object.write(heap, value, &self.name, &mut output)?;
        Ok(output.into_bytes())
    }
}

fn object(
    metadata: &AppMetadata,
    ty: &ClassMetadata,
    origin: AnnotationSite,
    active: &mut BTreeSet<&'static str>,
) -> Planned<Object> {
    if !active.insert(ty.name) {
        return Err(Unsupported(
            origin,
            "recursive JAXB properties are unsupported".into(),
        ));
    }
    let mut hierarchy = vec![ty];
    while let Some(parent) = hierarchy
        .last()
        .and_then(|c| c.superclass)
        .filter(|p| *p != "java.lang.Object")
    {
        let parent = metadata
            .classes
            .iter()
            .find(|c| c.name == parent && matches!(c.origin, Origin::Source { .. }))
            .ok_or_else(|| {
                Unsupported(origin, "JAXB superclass must have source metadata".into())
            })?;
        if hierarchy.iter().any(|c| c.name == parent.name) {
            return Err(Unsupported(origin, "cyclic JAXB superclass".into()));
        }
        hierarchy.push(parent);
    }
    let mut properties = Vec::<Property>::new();
    for owner in hierarchy.iter().rev() {
        if owner
            .fields
            .iter()
            .any(|f| f.modifiers & (0x0001 | 0x0008 | 0x0080) == 0x0001)
        {
            return Err(Unsupported(
                origin,
                "JAXB public fields are unsupported".into(),
            ));
        }
        for method in owner.methods {
            let Some((suffix, descriptor)) = readable(method) else {
                continue;
            };
            let tag = site(method.annotations, ELEMENT);
            let setter = format!("set{suffix}");
            let setter_descriptor = format!("({descriptor})V");
            if tag.is_none()
                && descriptor != LIST
                && !hierarchy.iter().any(|class| {
                    class.methods.iter().any(|m| {
                        m.id.name == setter
                            && m.id.descriptor == setter_descriptor
                            && m.modifiers & (0x0001 | 0x0008) == 0x0001
                    })
                })
            {
                continue;
            }
            let default = decap(suffix);
            let name = tag.map_or_else(|| Ok(default.clone()), |tag| xml_name(tag, &default))?;
            let context = tag.unwrap_or(origin);
            if properties.iter().any(|p| p.name == name) {
                return Err(Unsupported(
                    context,
                    format!("duplicate JAXB property {name}"),
                ));
            }
            let repeated = descriptor == LIST;
            let item = if repeated {
                method
                    .generic_signature
                    .and_then(|s| s.strip_prefix("()Ljava/util/List<"))
                    .and_then(|s| s.strip_suffix(">;"))
                    .ok_or_else(|| {
                        Unsupported(context, "JAXB List requires a concrete element type".into())
                    })?
            } else {
                descriptor
            };
            let kind = if matches!(
                item,
                "Ljava/lang/String;"
                    | "Ljava/lang/Integer;"
                    | "Ljava/lang/Long;"
                    | "I"
                    | "J"
                    | "Z"
                    | "Ljava/lang/Boolean;"
            ) {
                Kind::Scalar
            } else {
                let child = from_descriptor(metadata, item)
                    .ok_or_else(|| Unsupported(context, format!("unsupported JAXB type {item}")))?;
                Kind::Object(object(metadata, child, context, active)?)
            };
            properties.push(Property {
                site: tag,
                name,
                getter: method.id,
                repeated,
                kind,
            });
        }
    }
    active.remove(ty.name);
    Ok(Object {
        class: ty.name,
        properties,
    })
}

/// Reject unsupported annotation sites and shapes before generating a runnable app.
pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    for ty in metadata
        .classes
        .iter()
        .filter(|c| matches!(c.origin, Origin::Source { .. }))
    {
        for field in ty.fields {
            if let Some(tag) = site(field.annotations, ELEMENT) {
                return Err(
                    Unsupported(tag, "JAXB supports annotated getters, not fields".into())
                        .diagnostic(),
                );
            }
        }
        for method in ty.methods {
            if let Some(tag) = site(method.annotations, ELEMENT) {
                let (suffix, _) = readable(method).ok_or_else(|| {
                    Unsupported(tag, "JAXB element requires a public getter".into()).diagnostic()
                })?;
                xml_name(tag, &decap(suffix)).map_err(Unsupported::diagnostic)?;
            }
        }
        Plan::build(metadata, ty).map_err(Unsupported::diagnostic)?;
    }
    Ok(())
}

fn invalid(heap: &mut Heap) -> ultrafast_translate::runtime::Thrown {
    heap.throw_with_message(
        "java.lang.IllegalStateException",
        "unsupported JAXB response value",
    )
}

impl Object {
    fn handles(&self, site: &AnnotationSite) -> bool {
        self.properties.iter().any(|property| {
            property.site.as_ref() == Some(site)
                || matches!(&property.kind, Kind::Object(child) if child.handles(site))
        })
    }

    fn write(
        &self,
        heap: &mut Heap,
        value: Value,
        name: &str,
        output: &mut String,
    ) -> JavaResult<()> {
        if heap.class(value) != Some(self.class) {
            return Err(invalid(heap));
        }
        let offset = output.len();
        let _ = write!(output, "<{name}>");
        let body = output.len();
        for property in &self.properties {
            let result = heap.app_invoke(property.getter, Some(value), &[])?;
            if result == Value::Null {
                continue;
            }
            if property.repeated {
                let iterator = heap.invoke_virtual(result, "iterator()", &[])?;
                loop {
                    match heap.invoke_virtual(iterator, "hasNext()", &[])? {
                        Value::Boolean(true) => {}
                        Value::Boolean(false) => break,
                        _ => return Err(invalid(heap)),
                    }
                    let element = heap.invoke_virtual(iterator, "next()", &[])?;
                    property.element(heap, element, output)?;
                }
            } else {
                property.element(heap, result, output)?;
            }
        }
        if output.len() == body {
            output.truncate(offset);
            let _ = write!(output, "<{name}/>");
        } else {
            let _ = write!(output, "</{name}>");
        }
        Ok(())
    }
}

impl Property {
    fn element(&self, heap: &mut Heap, value: Value, output: &mut String) -> JavaResult<()> {
        if value == Value::Null {
            return Ok(());
        }
        if let Kind::Object(child) = &self.kind {
            return child.write(heap, value, &self.name, output);
        }
        let _ = write!(output, "<{}>", self.name);
        match heap.boxed_value(value).unwrap_or(value) {
            Value::Int(v) => {
                let _ = write!(output, "{v}");
            }
            Value::Long(v) => {
                let _ = write!(output, "{v}");
            }
            Value::Boolean(v) => {
                let _ = write!(output, "{v}");
            }
            _ => {
                let Some(units) = heap.string_units(value) else {
                    return Err(invalid(heap));
                };
                for ch in char::decode_utf16(units.iter().copied()) {
                    match ch {
                        Ok('&') => output.push_str("&amp;"),
                        Ok('<') => output.push_str("&lt;"),
                        Ok('>') => output.push_str("&gt;"),
                        Ok('\r') => output.push_str("&#13;"),
                        Ok(
                            ch @ ('\t'
                            | '\n'
                            | '\u{20}'..='\u{d7ff}'
                            | '\u{e000}'..='\u{fffd}'
                            | '\u{10000}'..='\u{10ffff}'),
                        ) => output.push(ch),
                        _ => return Err(invalid(heap)),
                    }
                }
            }
        }
        let _ = write!(output, "</{}>", self.name);
        Ok(())
    }
}

/// Type registration for the stateless differential entry point.
#[doc(hidden)]
pub fn oracle_type(_: &mut Heap) {}

/// Java-call shape used by the independent Spring XML converter differential.
#[doc(hidden)]
pub fn oracle(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [body] = *args else {
        return Err(invalid(heap));
    };
    let (Some(metadata), Some(name)) = (heap.app_metadata(), heap.class(body)) else {
        return Err(invalid(heap));
    };
    let plan = Plan::for_class(metadata, name)
        .ok()
        .flatten()
        .ok_or_else(|| invalid(heap))?;
    let bytes = plan.marshal(heap, body)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid(heap))?;
    Ok(heap.string(text.encode_utf16().collect()))
}
