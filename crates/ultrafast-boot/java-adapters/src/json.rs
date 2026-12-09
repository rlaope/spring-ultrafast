//! Bounded Jackson-style output for translated JavaBean response bodies.
use std::collections::{BTreeMap, BTreeSet};
use ultrafast_translate::runtime::{
    AppMetadata, ClassMetadata, Heap, JavaResult, MemberId, Origin, Value,
};

#[derive(Debug)]
pub(super) enum Plan {
    Scalar,
    List(Box<Self>),
    Object(&'static str, BTreeMap<String, (MemberId<'static>, Self)>),
}

fn class<'a>(metadata: &'a AppMetadata, binary: &str) -> Option<&'a ClassMetadata> {
    metadata
        .classes
        .iter()
        .find(|class| class.binary_name == binary && matches!(class.origin, Origin::Source { .. }))
}

impl Plan {
    pub fn for_class(metadata: &AppMetadata, binary: &str) -> Result<Self, String> {
        Self::object(metadata, binary, &mut BTreeSet::new())
    }

    fn object(
        metadata: &AppMetadata,
        binary: &str,
        active: &mut BTreeSet<&'static str>,
    ) -> Result<Self, String> {
        let ty = class(metadata, binary)
            .ok_or_else(|| format!("JSON response type {binary} is not translated"))?;
        if !active.insert(ty.name) {
            return Err(format!("recursive JSON properties on {binary}"));
        }
        let mut getters = BTreeMap::new();
        let mut current = Some(ty);
        while let Some(owner) = current {
            if owner
                .annotations
                .iter()
                .any(|a| a.name.contains(".jackson."))
                || owner.fields.iter().any(|f| {
                    f.modifiers & (0x0001 | 0x0008) == 0x0001
                        || f.annotations.iter().any(|a| a.name.contains(".jackson."))
                })
                || owner
                    .methods
                    .iter()
                    .any(|m| m.annotations.iter().any(|a| a.name.contains(".jackson.")))
            {
                return Err(format!(
                    "JSON response type {} uses public fields or Jackson modifiers",
                    owner.name
                ));
            }
            for method in owner.methods {
                if method.modifiers & (0x0001 | 0x0008 | 0x0040) != 0x0001 {
                    continue;
                }
                let id = method.id;
                let Some(ret) = id.descriptor.strip_prefix("()").filter(|ret| *ret != "V") else {
                    continue;
                };
                let Some(name) = id
                    .name
                    .strip_prefix("get")
                    .or_else(|| {
                        matches!(ret, "Z" | "Ljava/lang/Boolean;")
                            .then(|| id.name.strip_prefix("is"))
                            .flatten()
                    })
                    .filter(|name| !name.is_empty())
                else {
                    continue;
                };
                let name = super::forms::property_name(name);
                if getters.contains_key(&name) {
                    continue;
                }
                let plan = if ret == "Ljava/util/List;" {
                    let item = method
                        .generic_signature
                        .and_then(|sig| sig.strip_prefix("()Ljava/util/List<"))
                        .and_then(|sig| sig.strip_suffix(">;"))
                        .ok_or_else(|| {
                            format!("JSON list {binary}.{name} needs a concrete element type")
                        })?;
                    Self::List(Box::new(Self::value(metadata, item, active)?))
                } else {
                    Self::value(metadata, ret, active)?
                };
                getters.insert(name, (id, plan));
            }
            current = match owner.superclass {
                None | Some("java.lang.Object") => None,
                Some(parent) => Some(
                    metadata
                        .classes
                        .iter()
                        .find(|class| {
                            class.name == parent && matches!(class.origin, Origin::Source { .. })
                        })
                        .ok_or_else(|| format!("JSON superclass {parent} is not translated"))?,
                ),
            };
        }
        if getters.is_empty() {
            return Err(format!(
                "JSON response type {binary} lacks public bean properties"
            ));
        }
        active.remove(ty.name);
        Ok(Self::Object(ty.name, getters))
    }

    fn value(
        metadata: &AppMetadata,
        desc: &str,
        active: &mut BTreeSet<&'static str>,
    ) -> Result<Self, String> {
        if matches!(
            desc,
            "I" | "J"
                | "Z"
                | "Ljava/lang/Integer;"
                | "Ljava/lang/Long;"
                | "Ljava/lang/Boolean;"
                | "Ljava/lang/String;"
        ) {
            Ok(Self::Scalar)
        } else if let Some(binary) = desc
            .strip_prefix('L')
            .and_then(|desc| desc.strip_suffix(';'))
        {
            Self::object(metadata, &binary.replace('/', "."), active)
        } else {
            Err(format!("unsupported JSON response descriptor {desc}"))
        }
    }

    pub fn serialize(&self, heap: &mut Heap, value: Value) -> JavaResult<serde_json::Value> {
        use serde_json::Value as Json;
        if value == Value::Null {
            return Ok(Json::Null);
        }
        let invalid = |heap: &mut Heap| {
            heap.throw_with_message(
                "java.lang.IllegalStateException",
                "unexpected JSON response value",
            )
        };
        Ok(match self {
            Self::Scalar => match heap.boxed_value(value).unwrap_or(value) {
                Value::Int(value) => Json::from(value),
                Value::Long(value) => Json::from(value),
                Value::Boolean(value) => Json::from(value),
                _ => Json::from(super::views::string(heap, value)?),
            },
            Self::List(item) => {
                let iterator = heap.invoke_virtual(value, "iterator()", &[])?;
                let mut items = Vec::new();
                loop {
                    match heap.invoke_virtual(iterator, "hasNext()", &[])? {
                        Value::Boolean(true) => {
                            let elem = heap.invoke_virtual(iterator, "next()", &[])?;
                            items.push(item.serialize(heap, elem)?);
                        }
                        Value::Boolean(false) => break,
                        _ => return Err(invalid(heap)),
                    }
                }
                Json::Array(items)
            }
            Self::Object(ty, getters) => {
                if heap.class(value) != Some(ty) {
                    return Err(invalid(heap));
                }
                let mut output = serde_json::Map::new();
                for (name, (getter, child)) in getters {
                    let property = heap.app_invoke(*getter, Some(value), &[])?;
                    output.insert(name.clone(), child.serialize(heap, property)?);
                }
                Json::Object(output)
            }
        })
    }
}
