//! MVC arguments and mapped methods for a request-owned translated Java heap.

pub mod body;
pub mod pageable;

use ultrafast_translate::runtime::{AnnotationSite, Heap, JavaResult, MethodMetadata, Retention};
use ultrafast_translate::{Diagnostic, Kind};
use ultrafast_webmvc::web::HttpMethod;

const GET: &str = "org.springframework.web.bind.annotation.GetMapping";
const POST: &str = "org.springframework.web.bind.annotation.PostMapping";
const PUT: &str = "org.springframework.web.bind.annotation.PutMapping";
const DELETE: &str = "org.springframework.web.bind.annotation.DeleteMapping";

pub fn annotation(_: &mut Heap, _: AnnotationSite) -> JavaResult<()> {
    Ok(())
}

/// Choose the exact composed HTTP method without silently picking one of two mappings.
pub fn route_mapping(
    method: &MethodMetadata,
) -> Result<Option<(&AnnotationSite, HttpMethod)>, String> {
    let mut choice = None;
    for site in method.annotations.iter().filter(|site| runtime(site)) {
        let verb = match site.name {
            GET => HttpMethod::GET,
            POST => HttpMethod::POST,
            PUT => HttpMethod::PUT,
            DELETE => HttpMethod::DELETE,
            _ => continue,
        };
        if choice.replace((site, verb)).is_some() {
            return Err(annotation_error(
                site,
                "multiple request mapping annotations on one handler",
            ));
        }
    }
    Ok(choice)
}

fn runtime(site: &AnnotationSite) -> bool {
    matches!(site.retention, Retention::Runtime)
}

fn annotation_error(site: &AnnotationSite, reason: &str) -> String {
    located(site.name, site.file, site.line, Kind::Annotation, reason)
}

fn located(symbol: &str, file: &str, line: usize, kind: Kind, reason: &str) -> String {
    let diagnostic = Diagnostic {
        what: symbol.to_owned(),
        file: file.to_owned(),
        line,
        column: 1,
        kind: Some(kind),
        descriptor: None,
    };
    format!("{diagnostic}\n{reason}")
}
