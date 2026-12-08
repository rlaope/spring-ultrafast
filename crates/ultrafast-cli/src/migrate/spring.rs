use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use super::{
    Report,
    java::{self, Annotation, Decl, Program, elements, simple},
};

pub(super) const MVC_ANNOTATIONS: &str = "org.springframework.web.bind.annotation";

pub(super) fn stereotype(name: &str) -> Option<&'static str> {
    Some(match name {
        "RestController" => "ultrafast::webmvc::rest_controller",
        "Controller" => "ultrafast::webmvc::controller",
        "Service" => "ultrafast::service",
        "Component" => "ultrafast::component",
        "Repository" => "ultrafast::repository",
        _ => return None,
    })
}

pub(super) fn bean(ann: Annotation<'_>, report: &mut Report) -> Option<String> {
    let attribute = stereotype(ann.name())?;
    if ann.marker() {
        Some(attribute.into())
    } else if let Some(name) = ann.string().filter(|s| !s.is_empty()) {
        Some(format!("{attribute}(name = {name:?})"))
    } else {
        ann.report(
            report,
            "Unsupported stereotype arguments; bean registration withheld.",
        );
        None
    }
}

fn route_attribute(name: &str) -> Option<&'static str> {
    Some(match name {
        "RequestMapping" => "request_mapping",
        "GetMapping" => "get_mapping",
        "PostMapping" => "post_mapping",
        "PutMapping" => "put_mapping",
        "PatchMapping" => "patch_mapping",
        "DeleteMapping" => "delete_mapping",
        _ => return None,
    })
}

pub(super) fn is_mapping(ann: Annotation<'_>) -> bool {
    route_attribute(ann.name()).is_some()
}

pub(super) struct Mapping {
    pub attribute: String,
    pub paths: Vec<String>,
}

pub(super) fn mapping(
    program: &Program<'_>,
    decl: &Decl<'_>,
    ann: Annotation<'_>,
    report: &mut Report,
) -> Option<Mapping> {
    fn convert(program: &Program<'_>, decl: &Decl<'_>, ann: Annotation<'_>) -> Option<Mapping> {
        let attribute = route_attribute(ann.name())?;
        let mut rendered = Vec::new();
        let mut paths = Vec::new();
        let mut saw_path = false;
        for (key, value) in ann.args()? {
            if key == "method" {
                if attribute != "request_mapping" {
                    return None;
                }
                let mut methods = Vec::new();
                for node in elements(value) {
                    let method =
                        program.enum_value(decl, node, "RequestMethod", &[MVC_ANNOTATIONS])?;
                    if !matches!(
                        method.as_str(),
                        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "TRACE"
                    ) {
                        return None;
                    }
                    methods.push(format!("{method:?}"));
                }
                rendered.push(format!("method = [{}]", methods.join(", ")));
                continue;
            }
            let strings = elements(value)
                .into_iter()
                .map(|n| java::string(ann.source, n))
                .collect::<Option<Vec<_>>>()?;
            let key = match key {
                "path" | "value" => {
                    if saw_path || !strings.iter().all(|s| valid_path(s)) {
                        return None;
                    }
                    saw_path = true;
                    paths = strings.clone();
                    "path"
                }
                "consumes" | "produces" => {
                    if !strings.iter().all(|s| media_type(s)) {
                        return None;
                    }
                    key
                }
                "params" | "headers" => {
                    // Do not allow empty/malformed condition names to become unrestricted routes.
                    if !strings.iter().all(|s| {
                        let name = s.split('=').next().unwrap_or_default().trim_matches('!');
                        !name.is_empty()
                            && name
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                            && !s.bytes().any(|b| b.is_ascii_control())
                    }) {
                        return None;
                    }
                    key
                }
                _ => return None,
            };
            rendered.push(format!("{key} = {strings:?}"));
        }
        let attribute = if rendered.is_empty() {
            format!("ultrafast::webmvc::{attribute}")
        } else {
            format!("ultrafast::webmvc::{attribute}({})", rendered.join(", "))
        };
        Some(Mapping { attribute, paths })
    }
    let converted = convert(program, decl, ann);
    if converted.is_none() {
        ann.report(report, "Route not registered: this mapping uses unsupported paths, conditions, or nonliteral arguments.");
    }
    converted
}

fn valid_path(path: &str) -> bool {
    let mut variables = BTreeSet::new();
    path.split('/').all(|part| {
        if let Some(var) = part.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            let mut bytes = var.bytes();
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && variables.insert(var)
        } else {
            part.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
                && !matches!(part, "." | "..")
        }
    })
}

fn media_type(media: &str) -> bool {
    let media = media.strip_prefix('!').unwrap_or(media);
    media.split_once('/').is_some_and(|(ty, sub)| {
        (!ty.is_empty() && !sub.is_empty())
            && (ty != "*" || sub == "*")
            && [ty, sub].iter().all(|s| {
                s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-+.*_".contains(&b))
            })
    })
}

pub(super) fn compatible_paths(class: &[String], method: &[String]) -> bool {
    class.iter().all(|prefix| {
        method
            .iter()
            .all(|path| valid_path(&format!("{prefix}/{path}")))
    })
}

pub(super) fn transaction(ann: Annotation<'_>, report: &mut Report) -> Option<String> {
    fn convert(ann: Annotation<'_>) -> Option<String> {
        let mut options = Vec::new();
        for (key, node) in ann.args()? {
            let text = java::compact(ann.source.text(node));
            let (rust, value) = match key {
                "readOnly" if matches!(text.as_str(), "true" | "false") => ("read_only", text),
                "timeout" => (
                    "timeout",
                    text.parse::<i32>().ok().filter(|n| *n >= 0)?.to_string(),
                ),
                "propagation" => {
                    let val = simple(&text);
                    if !matches!(
                        val,
                        "REQUIRED"
                            | "SUPPORTS"
                            | "MANDATORY"
                            | "REQUIRES_NEW"
                            | "NOT_SUPPORTED"
                            | "NEVER"
                            | "NESTED"
                    ) {
                        return None;
                    }
                    ("propagation", format!("{val:?}"))
                }
                "isolation" => {
                    let val = simple(&text);
                    if !matches!(
                        val,
                        "DEFAULT"
                            | "READ_UNCOMMITTED"
                            | "READ_COMMITTED"
                            | "REPEATABLE_READ"
                            | "SERIALIZABLE"
                    ) {
                        return None;
                    }
                    ("isolation", format!("{val:?}"))
                }
                "value" | "transactionManager" => {
                    if options
                        .iter()
                        .any(|s: &String| s.starts_with("transaction_manager"))
                    {
                        return None;
                    }
                    (
                        "transaction_manager",
                        format!("{:?}", java::string(ann.source, node)?),
                    )
                }
                "label" => {
                    for label in elements(node) {
                        options.push(format!("label = {:?}", java::string(ann.source, label)?));
                    }
                    continue;
                }
                _ => return None,
            };
            options.push(format!("{rust} = {value}"));
        }
        let mut out = "ultrafast::tx::transactional".to_owned();
        if !options.is_empty() {
            out.push_str(&format!("({})", options.join(", ")));
        }
        Some(out)
    }
    let converted = convert(ann);
    if converted.is_none() {
        ann.report(
            report,
            "Transactional settings require manual migration; no weaker transaction is generated.",
        );
    }
    converted
}

pub(super) fn value(ann: Annotation<'_>, ty: &str, report: &mut Report) -> Option<String> {
    let expression = ann.string().filter(|s| {
        matches!(
            ty,
            "String" | "bool" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64"
        ) && s
            .strip_prefix("${")
            .and_then(|s| s.strip_suffix('}'))
            .is_some_and(|inner| !inner.is_empty() && !inner.contains(['{', '}']))
    });
    if expression.is_none() {
        ann.report(report, "Only scalar @Value property placeholders (${key} or ${key:default}) are supported; no value is fabricated.");
    }
    expression
}

pub(super) fn binding(
    program: &Program<'_>,
    decl: &Decl<'_>,
    param: Node<'_>,
    ty: &str,
) -> Option<String> {
    let source = decl.source;
    let mut annotations = java::annotations(source, param);
    let ann = annotations.next()?;
    if annotations.next().is_some() || !program.annotation_in(decl, ann, &[MVC_ANNOTATIONS]) {
        return None;
    }
    let kind = match ann.name() {
        "RequestParam" => "request_param",
        "PathVariable" => "path_variable",
        "RequestHeader" => "request_header",
        "CookieValue" => "cookie_value",
        _ => return None,
    };
    if !matches!(
        ty,
        "String" | "bool" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64"
    ) {
        return None;
    }
    let mut params = ann.args()?;
    let name = match (params.remove("name"), params.remove("value")) {
        (None, None) => source.field(param, "name").to_owned(),
        (Some(n), None) | (None, Some(n)) => java::string(source, n)?,
        _ => return None,
    };
    if name.is_empty() {
        return None;
    }
    let required = match params.remove("required").map(|n| source.text(n)) {
        None | Some("true") => true,
        Some("false") => false,
        _ => return None,
    };
    let default = params
        .remove("defaultValue")
        .map(|n| java::string(source, n));
    if !params.is_empty() {
        return None;
    }
    let (attribute, ty) = match default {
        Some(Some(value)) if kind != "path_variable" => (
            format!("{kind}(name = {name:?}, default_value = {value:?})"),
            ty.to_owned(),
        ),
        Some(_) => return None,
        None if !required => (format!("{kind}({name:?})"), format!("Option<{ty}>")),
        None => (format!("{kind}({name:?})"), ty.to_owned()),
    };
    Some(format!(
        "#[{attribute}] _{}: {ty}",
        java::name(source.field(param, "name"), false).trim_start_matches("r#")
    ))
}

pub(super) fn literal_args(ann: Annotation<'_>, key: &str) -> Option<Option<String>> {
    let mut args: BTreeMap<_, _> = ann.args()?;
    let val = match args.remove(key) {
        Some(n) => Some(java::string(ann.source, n)?),
        None => None,
    };
    if args.is_empty() { Some(val) } else { None }
}
