use super::{Codegen, add, constructor, flags, id, kids, method_return, record, sym, ty};
use std::collections::{BTreeMap, BTreeSet};

fn property_name(suffix: &str) -> Option<String> {
    let mut chars = suffix.chars();
    let first = chars.next()?;
    if !first.is_uppercase() {
        return None;
    }
    if chars.next().is_some_and(char::is_uppercase) {
        return Some(suffix.into());
    }
    Some(first.to_lowercase().chain(suffix.chars().skip(1)).collect())
}

impl Codegen<'_> {
    pub(super) fn spel(&self) -> String {
        let mut accessors = String::new();
        let mut factories = BTreeSet::new();
        for (&name, class) in &self.classes {
            let mut getters = BTreeMap::new();
            let mut lineage = vec![name];
            let mut seen = BTreeSet::new();
            while let Some(owner) = lineage.pop() {
                if !seen.insert(owner) {
                    continue;
                }
                let Some(def) = self.classes.get(owner) else {
                    continue;
                };
                for method in &def.methods {
                    if constructor(method)
                        || flags(method, "private")
                        || !(def.node.kind == "INTERFACE" || flags(method, "public"))
                        || kids(method, "Parameters").next().is_some()
                    {
                        continue;
                    }
                    let ret = method_return(method);
                    if ret == "void" {
                        continue;
                    }
                    let Some(key) = id(method) else {
                        continue;
                    };
                    if flags(method, "static") {
                        if owner == name {
                            factories.insert(key);
                        }
                        continue;
                    }
                    let Some(symbol) = sym(method) else {
                        continue;
                    };
                    let op = symbol
                        .name
                        .strip_prefix("is")
                        .filter(|_| ret == "boolean")
                        .and_then(property_name)
                        .map(|n| (n, true))
                        .or_else(|| {
                            symbol
                                .name
                                .strip_prefix("get")
                                .and_then(property_name)
                                .map(|n| (n, false))
                        });
                    if let Some((prop, boolean)) = op {
                        let entry = getters.entry(prop).or_insert((key, ret, boolean));
                        if boolean && !entry.2 {
                            *entry = (key, ret, boolean);
                        }
                    }
                }
                lineage.extend(def.interfaces.iter().rev().copied());
                lineage.extend(def.parent);
            }
            for (prop, (key, ret, _)) in getters {
                add(
                    &mut accessors,
                    format_args!("({name:?},{prop:?}) => Some(({key:?},{ret:?})),\n"),
                );
            }
            if class.node.kind == "RECORD" {
                for component in record::components(class) {
                    if let Some(prop) = component.name.as_deref() {
                        let signature = format!("{name}#{prop}()");
                        add(
                            &mut accessors,
                            format_args!(
                                "({name:?},{prop:?}) => Some(({signature:?},{:?})),\n",
                                ty(component)
                            ),
                        );
                    }
                }
            }
        }
        let factories = factories.into_iter().collect::<Vec<_>>();
        let adapter = include_str!("../generated_spel.rs.in");
        format!(
            "#[cfg(feature = \"spel\")]\npub mod spel {{\n{adapter}\nfn property(class:&str,name:&str) -> Option<(&'static str,&'static str)> {{ match (class,name) {{ {accessors} _ => None }} }}\nfn factory(symbol:&str) -> bool {{ {factories:?}.contains(&symbol) }}\n}}\n"
        )
    }
}
