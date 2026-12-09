use serde_json::{Value, json};
use std::{fs, io, path::Path};
use ultrafast_javac::{Error, hir::Stats};
use ultrafast_translate::Diagnostic;

mod issue;
pub(super) use issue::IssueLinks;

pub(super) const NO_LINK: &str =
    "Issue link unavailable: no reportable source line or fields exceed the URL limit.";

pub(super) fn translation_url(links: &IssueLinks<'_>, diagnostic: &Diagnostic) -> Option<String> {
    let url = diagnostic.issue_url();
    links.url(
        &url,
        &diagnostic.file,
        diagnostic.line,
        diagnostic.kind.is_some(),
    )
}

fn area(symbol: &str) -> (&'static str, &'static str) {
    if symbol.starts_with("java.")
        || [
            "javax.crypto.",
            "javax.net.",
            "javax.management.",
            "javax.naming.",
            "javax.sql.",
            "javax.security.",
            "javax.xml.parsers.",
            "javax.xml.transform.",
        ]
        .iter()
        .any(|p| symbol.starts_with(p))
    {
        ("jdk", "jdk")
    } else if symbol.starts_with("org.springframework.") {
        ("spring", "spring-api")
    } else if symbol.starts_with("jakarta.") {
        ("jakarta", "spring-api")
    } else {
        ("libs", "libs")
    }
}

pub(super) fn write(
    path: &Path,
    links: &IssueLinks<'_>,
    stats: Stats,
    diagnostics: &[Diagnostic],
) -> io::Result<()> {
    let mut symbols = json!({"jdk": [], "spring": [], "jakarta": [], "libs": []});
    let mut constructs = Vec::new();
    for diagnostic in diagnostics {
        let mut item = json!({
            "code": diagnostic.code(),
            "file": diagnostic.file,
            "line": diagnostic.line,
            "column": diagnostic.column,
            "issue_url": translation_url(links, diagnostic),
        });
        if let Some(kind) = &diagnostic.kind {
            let (area, owner) = area(
                diagnostic
                    .what
                    .split_once(" (")
                    .map_or(diagnostic.what.as_str(), |(symbol, _)| symbol),
            );
            item["symbol"] = json!(
                diagnostic
                    .what
                    .split_once(" (")
                    .map_or(diagnostic.what.as_str(), |(symbol, _)| symbol)
            );
            item["what"] = json!(diagnostic.what);
            item["kind"] = json!(format!("{kind:?}").to_ascii_lowercase());
            item["descriptor"] = json!(diagnostic.descriptor);
            item["owner"] = json!(owner);
            if let Some(group) = symbols[area].as_array_mut() {
                group.push(item);
            }
        } else {
            item["what"] = json!(diagnostic.what);
            constructs.push(item);
        }
    }
    save(
        path,
        &json!({
            "version": 1,
            "java_release": links.release,
            "source_files": stats.units,
            "resolved_references": stats.resolved,
            "unresolved_references": stats.unresolved,
            "attribution_errors": [],
            "unsupported_constructs": constructs,
            "unsupported_symbols": symbols,
        }),
    )
}

pub(super) fn attribution_failure(
    path: &Path,
    links: &IssueLinks<'_>,
    error: &Error,
) -> io::Result<()> {
    let diagnostics = match error {
        Error::Diagnostics(items) => items.iter().map(|d| {
            let url = d.issue_url();
            let issue_url = links.url(&url, &d.file, d.line, false);
            json!({"code": d.code, "what": d.what, "file": d.file, "line": d.line, "column": d.column, "issue_url": issue_url})
        }).collect(),
        _ => vec![json!({"what": error.to_string()})],
    };
    save(
        path,
        &json!({
            "version": 1,
            "java_release": links.release,
            "attribution_errors": diagnostics,
            "unsupported_constructs": [],
            "unsupported_symbols": {"jdk": [], "spring": [], "jakarta": [], "libs": []},
        }),
    )
}

fn save(path: &Path, value: &Value) -> io::Result<()> {
    let mut json = serde_json::to_vec_pretty(value)?;
    json.push(b'\n');
    fs::write(path, json)
}
