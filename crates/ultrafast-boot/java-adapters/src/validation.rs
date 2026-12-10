//! Validation of translated Java fields without serialization or runtime reflection.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock},
};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, FieldMetadata, Heap, JavaResult,
    MemberId, MethodMetadata, Origin, Retention, Value,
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
    Email,
    Cascade,
}

struct Rule {
    check: Check,
    annotation: &'static str,
    groups: Vec<&'static str>,
    template: &'static str,
}

fn reject(site: &AnnotationSite, what: &str) -> String {
    ultrafast_boot::unsupported_api(
        "UF0100",
        site.name,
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
        Some("Email")
            if string("regexp") == Some(".*")
                && matches!(value("flags"), Some(AnnotationValue::Array([]))) =>
        {
            Check::Email
        }
        None if site.name == VALID => Check::Cascade,
        _ => return Err(reject(site, "constraint or constraint options")),
    };
    if let (Some(descriptor), Check::NotBlank | Check::Size(_, _) | Check::Telephone | Check::Email) =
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
    // The plan contains static field metadata and validation rules, not objects.
    heap.set_native_leaf(reference, Arc::clone(&plan))?;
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

fn record_copy(
    class: &ClassMetadata,
    method: &MethodMetadata,
    parameter: Option<usize>,
    annotation: &AnnotationSite,
) -> bool {
    if class.superclass != Some("java.lang.Record") {
        return false;
    }
    let components = || {
        class
            .fields
            .iter()
            .filter(|field| field.modifiers & 0x001a == 0x0012)
    };
    let same = |field: &FieldMetadata| {
        field.annotations.iter().any(|site| {
            site.name == annotation.name
                && site.retention == annotation.retention
                && site.arguments == annotation.arguments
                && site.file == annotation.file
        })
    };
    match parameter {
        Some(index) if method.id.name == "<init>" => {
            let fields = components().collect::<Vec<_>>();
            fields.len() == method.parameters.len()
                && fields.iter().zip(method.parameters).all(|(field, param)| {
                    param.name == Some(field.id.name) && param.descriptor == field.id.descriptor
                })
                && fields.get(index).is_some_and(|field| same(field))
        }
        None if method.parameters.is_empty() && method.origin == class.origin => {
            components().any(|field| {
                method.id.name == field.id.name
                    && method.id.descriptor.strip_prefix("()") == Some(field.id.descriptor)
                    && same(field)
            })
        }
        _ => false,
    }
}

/// Register the constraints actually consumed by this MVC argument plan.
pub(super) fn consume(
    metadata: &AppMetadata,
    class: &str,
    source: &AnnotationSite,
    used: &mut super::servlet::UsedSites,
) -> Result<(), String> {
    let mut pending = vec![class.to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let class = metadata
            .classes
            .iter()
            .find(|c| {
                (c.name == name || c.binary_name == name)
                    && matches!(c.origin, Origin::Source { .. })
            })
            .ok_or_else(|| reject(source, "request body validation requires a translated bean"))?;
        if let Some(parent) = class
            .superclass
            .filter(|name| !matches!(*name, "java.lang.Object" | "java.lang.Record"))
        {
            pending.push(parent.into());
        }
        for field in class.fields {
            for site in field.annotations.iter().filter(|site| is_validation(site)) {
                let plan = rule(site, Some(field.id.descriptor))?;
                used.insert((site.target, site.name));
                if matches!(plan.check, Check::Cascade) {
                    let name = field
                        .id
                        .descriptor
                        .strip_prefix('L')
                        .and_then(|d| d.strip_suffix(';'))
                        .ok_or_else(|| reject(site, "cascade target is not a translated bean"))?;
                    pending.push(name.replace('/', "."));
                }
            }
        }
        for method in class.methods {
            for site in method.annotations.iter().filter(|site| is_validation(site)) {
                if record_copy(class, method, None, site) {
                    used.insert((site.target, site.name));
                }
            }
            for (index, parameter) in method.parameters.iter().enumerate() {
                for site in parameter
                    .annotations
                    .iter()
                    .filter(|site| is_validation(site))
                {
                    if record_copy(class, method, Some(index), site) {
                        used.insert((site.target, site.name));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Validate only generated metadata. No Java object, field or getter is read at build time.
pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    for class in metadata
        .classes
        .iter()
        .filter(|class| matches!(class.origin, Origin::Source { .. }))
    {
        if let Some(site) = class.annotations.iter().find(|site| is_validation(site)) {
            return Err(reject(site, "validation outside a field"));
        }
        let mvc = !metadata.boot_calls.is_empty()
            && metadata
                .classpath
                .iter()
                .any(|c| c.binary_name == "jakarta.servlet.Servlet");
        for method in class.methods {
            for site in method.annotations.iter().filter(|site| is_validation(site)) {
                if !record_copy(class, method, None, site) {
                    return Err(reject(site, "validation outside a field"));
                }
            }
            for (index, param) in method.parameters.iter().enumerate() {
                for site in param.annotations.iter().filter(|site| is_validation(site)) {
                    // Boot separately checks that the MVC plan consumes this exact `@Valid`.
                    if !(mvc && site.name == VALID)
                        && !record_copy(class, method, Some(index), site)
                    {
                        return Err(reject(site, "validation outside a field"));
                    }
                }
            }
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
        Check::Email => String::from_utf16(text).is_ok_and(|value| email(&value)),
        Check::Telephone => text.len() == 10 && text.iter().all(|c| (u16::from(b'0')..=u16::from(b'9')).contains(c)),
        _ => false,
    })
}

// Hibernate Validator's default @Email is not an RFC mailbox parser. In
// particular it accepts empty input, single-label domains and quoted atoms.
fn email(value: &str) -> bool {
    static LOCAL: LazyLock<regex::Regex> = LazyLock::new(|| {
        let atom = r"[a-z0-9!#$%&'*+/=?^_`{|}~\u{80}-\u{ffff}-]+";
        let quoted = r#""(?:[a-z0-9!#$%&'*.(),<>\[\]:; @+/=?^_`{|}~\u{80}-\u{ffff}-]|\\[\\"])+""#;
        let part = format!("(?:{atom}|{quoted})");
        regex::Regex::new(&format!(r"\A(?i:{part}(?:\.{part})*)\z"))
            .expect("constant Hibernate local-part grammar")
    });
    static DOMAIN: LazyLock<regex::Regex> = LazyLock::new(|| {
        let atom = r"[a-z0-9!#$%&'*+/=?^_`{|}~\u{80}-\u{ffff}]+";
        let label = format!("{atom}(?:-+{atom})*");
        regex::Regex::new(&format!(r"\A(?i:{label}(?:\.{label})*)\z"))
            .expect("constant Hibernate domain grammar")
    });
    if value.is_empty() {
        return true;
    }
    let Some((local, domain)) = value.rsplit_once('@') else {
        return false;
    };
    if local.encode_utf16().count() > 64 || !LOCAL.is_match(local) {
        return false;
    }
    if let Some(literal) = domain.strip_prefix('[').and_then(|d| d.strip_suffix(']')) {
        if let Some((label, addr)) = literal.split_once(':') {
            return label.eq_ignore_ascii_case("ipv6")
                && addr.parse::<std::net::Ipv6Addr>().is_ok();
        }
        let mut octets = literal.split('.');
        return (0..4).all(|_| {
            octets.next().is_some_and(|o| {
                (1..=3).contains(&o.len()) && o.bytes().all(|b| b.is_ascii_digit())
            })
        }) && octets.next().is_none();
    }
    if !DOMAIN.is_match(domain) {
        return false;
    }
    let valid_length =
        |ascii: &str| ascii.len() <= 255 && ascii.split('.').all(|label| label.len() <= 63);
    if domain.is_ascii() {
        valid_length(domain)
    } else {
        idna::domain_to_ascii(domain).is_ok_and(|ascii| valid_length(&ascii))
    }
}

/// Native defaults for the translated German constraint messages, after application lookup.
pub(super) fn locale_message(key: &str, locale: &str) -> Option<&'static str> {
    let language = locale.split(['-', '_']).next()?;
    if !language.eq_ignore_ascii_case("de") {
        return None;
    }
    match key.strip_prefix(CONSTRAINTS)? {
        "NotBlank.message" => Some("darf nicht leer sein"),
        "Email.message" => Some("muss eine gültige E-Mail-Adresse sein"),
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
        Some("jakarta.validation.constraints.Email.message") => {
            "must be a well-formed email address"
        }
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
