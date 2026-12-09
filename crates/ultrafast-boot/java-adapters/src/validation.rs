//! Validation of translated Java fields without serialization or runtime reflection.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, Heap, JavaResult, MemberId, Origin, Retention,
    Value,
};

const VALID: &str = "jakarta.validation.Valid";
const CONSTRAINTS: &str = "jakarta.validation.constraints.";
const DEFAULT: &str = "jakarta.validation.groups.Default";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Violation {
    pub path: String,
    pub constraint: &'static str,
    pub message: String,
}

#[derive(Clone, Copy)]
enum Check {
    NotBlank,
    NotNull,
    Size(i32, i32),
    Telephone,
    Cascade,
}

struct Rule {
    check: Check,
    annotation: &'static str,
    groups: Vec<&'static str>,
    template: &'static str,
}

fn reject(site: &AnnotationSite, what: &str) -> String {
    super::unsupported(
        "UF0100",
        &format!("{} {what}", site.name),
        site.file,
        site.line,
    )
}

fn is_validation(site: &AnnotationSite) -> bool {
    site.retention == Retention::Runtime
        && (site.name == VALID
            || site.name.starts_with(CONSTRAINTS)
            || matches!(
                site.name,
                "jakarta.validation.GroupSequence" | "jakarta.validation.groups.ConvertGroup"
            ))
}

fn rule(site: &AnnotationSite, descriptor: Option<&str>) -> Result<Rule, String> {
    let value = |key| {
        site.arguments
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value)
    };
    let string = |key| match value(key) {
        Some(AnnotationValue::Constant("STRING", text)) => Some(*text),
        _ => None,
    };
    let integer = |key| match value(key) {
        Some(AnnotationValue::Constant("INT", n)) => n.parse::<i32>().ok(),
        _ => None,
    };
    let groups = match value("groups") {
        None | Some(AnnotationValue::Array([])) => vec![DEFAULT],
        Some(AnnotationValue::Array(values)) => values
            .iter()
            .map(|value| match value {
                AnnotationValue::Class(class) => Ok(*class),
                _ => Err(reject(site, "non-class group")),
            })
            .collect::<Result<_, _>>()?,
        _ => return Err(reject(site, "invalid group metadata")),
    };
    let check = match site.name.strip_prefix(CONSTRAINTS) {
        Some("NotNull") => Check::NotNull,
        Some("NotBlank") => Check::NotBlank,
        Some("Size") => {
            let min = integer("min").ok_or_else(|| reject(site, "missing Size.min"))?;
            let max = integer("max").ok_or_else(|| reject(site, "missing Size.max"))?;
            if min < 0 || max < min {
                return Err(reject(site, "invalid Size range"));
            }
            Check::Size(min, max)
        }
        Some("Pattern")
            if string("regexp") == Some(r"\d{10}")
                && matches!(value("flags"), Some(AnnotationValue::Array([]))) =>
        {
            Check::Telephone
        }
        None if site.name == VALID => Check::Cascade,
        _ => return Err(reject(site, "constraint or constraint options")),
    };
    if let (Some(descriptor), Check::NotBlank | Check::Size(_, _) | Check::Telephone) =
        (descriptor, check)
        && descriptor != "Ljava/lang/String;"
    {
        return Err(reject(site, "non-String constraint target"));
    }
    let template = if matches!(check, Check::Cascade) {
        ""
    } else {
        string("message").ok_or_else(|| reject(site, "missing or invalid constraint message"))?
    };
    if template.contains("${") || template.contains('\\') {
        return Err(reject(site, "EL or escaped constraint message"));
    }
    Ok(Rule {
        check,
        annotation: site.name,
        groups,
        template,
    })
}

const HEAP_PLAN: &str = "ultrafast.validation#plan";

pub fn annotation(heap: &mut Heap, _: AnnotationSite) -> JavaResult<()> {
    installed_plan(heap).map(|_| ())
}

fn installed_plan(heap: &mut Heap) -> JavaResult<Arc<Plan>> {
    if let Ok(reference) = heap.get_static(HEAP_PLAN) {
        return heap
            .native_mut::<Arc<Plan>>(reference)
            .map(|plan| Arc::clone(plan));
    }
    let Some(metadata) = heap.app_metadata() else {
        return Err(heap.throw("java.lang.IllegalStateException"));
    };
    let plan = Arc::new(
        Plan::build(metadata)
            .map_err(|error| heap.throw_with_message("java.lang.IllegalStateException", &error))?,
    );
    let reference = heap.object("ultrafast.validation.Plan", &[]);
    heap.set_native(reference, Arc::clone(&plan))?;
    heap.set_static(HEAP_PLAN, reference);
    Ok(plan)
}

/// Validate within the existing execution; the cached plan never holds Java references.
pub fn validate(
    heap: &mut Heap,
    bean: Value,
    groups: &[&str],
    lookup: &dyn Fn(&str) -> Option<String>,
) -> JavaResult<Vec<Violation>> {
    installed_plan(heap)?.validate(heap, bean, groups, lookup)
}

/// Validate only generated metadata. No Java object, field or getter is read at build time.
pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    for class in metadata
        .classes
        .iter()
        .filter(|class| matches!(class.origin, Origin::Source { .. }))
    {
        let mut other = class
            .annotations
            .iter()
            .chain(class.methods.iter().flat_map(|method| {
                method
                    .annotations
                    .iter()
                    .chain(method.parameters.iter().flat_map(|param| {
                        // Boot's servlet plan must consume this exact site or its separate
                        // preflight rejects the parameter as an unsupported integration.
                        let mvc_form = !metadata.boot_calls.is_empty()
                            && metadata
                                .classpath
                                .iter()
                                .any(|c| c.binary_name == "jakarta.servlet.Servlet");
                        param
                            .annotations
                            .iter()
                            .filter(move |site| !(mvc_form && site.name == VALID))
                    }))
            }));
        if let Some(site) = other.find(|site| is_validation(site)) {
            return Err(reject(site, "validation outside a field"));
        }
        for field in class.fields {
            for site in field.annotations.iter().filter(|site| is_validation(site)) {
                let rule = rule(site, Some(field.id.descriptor))?;
                if field.modifiers & 0x0008 != 0 {
                    return Err(reject(site, "static constraint field"));
                }
                if matches!(rule.check, Check::Cascade) {
                    let id = field
                        .id
                        .descriptor
                        .strip_prefix('L')
                        .and_then(|s| s.strip_suffix(';'))
                        .map(|s| s.replace('/', "."));
                    if !id.as_deref().is_some_and(|id| {
                        metadata.classes.iter().any(|target| {
                            target.binary_name == id
                                && matches!(target.origin, Origin::Source { .. })
                        })
                    }) {
                        return Err(reject(site, "cascade target is not a translated bean"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// A field validation plan tied to the static metadata of its execution.
/// Localized/application message bundles can provide a replacement by key;
/// English defaults are used when the lookup has no value for a constraint.
pub struct Plan {
    fields: BTreeMap<&'static str, Vec<(MemberId<'static>, Vec<Rule>)>>,
    parents: BTreeMap<&'static str, &'static str>,
}

impl Plan {
    pub fn build(metadata: &AppMetadata) -> Result<Self, String> {
        preflight(metadata)?;
        let mut plan = Self {
            fields: BTreeMap::new(),
            parents: BTreeMap::new(),
        };
        for class in metadata
            .classes
            .iter()
            .filter(|class| matches!(class.origin, Origin::Source { .. }))
        {
            if let Some(parent) = class.superclass {
                plan.parents.insert(class.name, parent);
            }
            let fields = class
                .fields
                .iter()
                .filter_map(|field| {
                    let items = field
                        .annotations
                        .iter()
                        .filter(|site| is_validation(site))
                        .map(|site| rule(site, Some(field.id.descriptor)))
                        .collect::<Result<Vec<_>, _>>();
                    match items {
                        Ok(items) if items.is_empty() => None,
                        items => Some(items.map(|items| (field.id, items))),
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            plan.fields.insert(class.name, fields);
        }
        Ok(plan)
    }

    /// Check a live object using Java group assignability and original field identities.
    /// The lookup is for Bean Validation bundle keys (not MVC's field-code list).
    pub fn validate(
        &self,
        heap: &mut Heap,
        bean: Value,
        groups: &[&str],
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> JavaResult<Vec<Violation>> {
        if bean == Value::Null {
            return Err(heap.throw_with_message(
                "java.lang.IllegalArgumentException",
                "HV000116: The object to be validated must not be null.",
            ));
        }
        let mut visit = Visit {
            plan: self,
            groups: if groups.is_empty() {
                &[DEFAULT]
            } else {
                groups
            },
            lookup,
            ancestors: Vec::new(),
            violations: BTreeSet::new(),
        };
        visit.bean(heap, bean, "")?;
        Ok(visit.violations.into_iter().collect())
    }
}

struct Visit<'a> {
    plan: &'a Plan,
    groups: &'a [&'a str],
    lookup: &'a dyn Fn(&str) -> Option<String>,
    ancestors: Vec<Value>,
    violations: BTreeSet<Violation>,
}

impl Visit<'_> {
    fn bean(&mut self, heap: &mut Heap, bean: Value, prefix: &str) -> JavaResult<()> {
        if bean == Value::Null || self.ancestors.contains(&bean) {
            return Ok(());
        }
        let Some(class) = heap.class(bean) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let Some((&class, _)) = self.plan.fields.get_key_value(class) else {
            return Err(heap.throw_with_message(
                "java.lang.IllegalStateException",
                "validation target is not a translated bean",
            ));
        };
        self.ancestors.push(bean);
        let mut next = Some(class);
        while let Some(class) = next {
            if let Some(fields) = self.plan.fields.get(class) {
                for (id, rules) in fields {
                    let path = if prefix.is_empty() {
                        id.name.to_owned()
                    } else {
                        format!("{prefix}.{}", id.name)
                    };
                    let value = heap.app_read_field(*id, Some(bean))?;
                    for rule in rules {
                        if matches!(rule.check, Check::Cascade) {
                            self.bean(heap, value, &path)?;
                            continue;
                        }
                        if !self.groups.iter().any(|group| {
                            rule.groups
                                .iter()
                                .any(|declared| heap.is_assignable(group, declared))
                        }) {
                            continue;
                        }
                        if !passes(heap, value, rule.check)? {
                            self.violations.insert(Violation {
                                path: path.clone(),
                                constraint: rule.annotation,
                                message: message(rule, self.lookup),
                            });
                        }
                    }
                }
            }
            next = self.plan.parents.get(class).copied();
        }
        self.ancestors.pop();
        Ok(())
    }
}

fn passes(heap: &mut Heap, value: Value, check: Check) -> JavaResult<bool> {
    match check {
        Check::NotNull => return Ok(value != Value::Null),
        Check::Cascade => return Err(heap.throw("java.lang.VerifyError")),
        _ => (),
    }
    if value == Value::Null {
        return Ok(!matches!(check, Check::NotBlank));
    }
    let Some(text) = heap.string_units(value) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(match check {
        Check::NotBlank => text.iter().any(|unit| !matches!(*unit, 0x0009..=0x000d | 0x001c..=0x0020 | 0x1680 | 0x2000..=0x2006 | 0x2008..=0x200a | 0x2028 | 0x2029 | 0x205f | 0x3000)),
        Check::Size(min, max) => (min as usize..=max as usize).contains(&text.len()),
        Check::Telephone => text.len() == 10 && text.iter().all(|c| (u16::from(b'0')..=u16::from(b'9')).contains(c)),
        _ => false,
    })
}

/// Native defaults for the translated German constraint messages, after application lookup.
pub(super) fn locale_message(key: &str, locale: &str) -> Option<&'static str> {
    let language = locale.split(['-', '_']).next()?;
    if !language.eq_ignore_ascii_case("de") {
        return None;
    }
    match key.strip_prefix(CONSTRAINTS)? {
        "NotBlank.message" => Some("darf nicht leer sein"),
        "NotNull.message" => Some("darf nicht null sein"),
        "Size.message" => Some("Größe muss zwischen {min} und {max} sein"),
        "Pattern.message" => Some("muss mit \"{regexp}\" übereinstimmen"),
        _ => None,
    }
}

fn message(rule: &Rule, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let key = rule
        .template
        .strip_prefix('{')
        .and_then(|text| text.strip_suffix('}'))
        .filter(|text| !text.contains(['{', '}']));
    let localized = key.and_then(lookup);
    let fallback = match key {
        Some("jakarta.validation.constraints.NotBlank.message") => "must not be blank",
        Some("jakarta.validation.constraints.NotNull.message") => "must not be null",
        Some("jakarta.validation.constraints.Size.message") => {
            "size must be between {min} and {max}"
        }
        Some("jakarta.validation.constraints.Pattern.message") => "must match \"{regexp}\"",
        _ => rule.template,
    };
    let template = localized.as_deref().unwrap_or(fallback);
    match rule.check {
        Check::Size(min, max) => template
            .replace("{min}", &min.to_string())
            .replace("{max}", &max.to_string()),
        Check::Telephone => template.replace("{regexp}", r"\d{10}"),
        _ => template.to_owned(),
    }
}
