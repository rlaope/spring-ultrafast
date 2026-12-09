//! Render issue links where the build still has the original application inputs.
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};
use ultrafast_javac::hir::{ClassDeclaration, DeclarationOrigin};
use ultrafast_translate::Resource;

const FORM: &str =
    "https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml";
// Leave headroom under common 2 KiB request-line limits as well as GitHub's limit.
const URL_LIMIT: usize = 2_000;

pub(in crate::build) struct IssueLinks<'a> {
    pub root: &'a Path,
    pub release: u8,
    pub declarations: &'a [ClassDeclaration],
    pub classes: Option<&'a BTreeMap<String, String>>,
    pub resources: &'a [Resource],
}

impl IssueLinks<'_> {
    pub fn url(&self, url: &str, file: &str, line: usize, symbol: bool) -> Option<String> {
        let query = url.strip_prefix(FORM)?.strip_prefix('&')?;
        let fields = query.split('&').filter_map(|p| p.split_once('='));
        let param = |key| {
            fields
                .clone()
                .find(|(k, _)| *k == key)
                .and_then(|(_, v)| decode(v))
        };
        let code = param("uf-code")?;
        if !valid_code(&code) {
            return None;
        }
        let fqn = param("fqn")?;
        let fqn = if symbol && code == "UF0001" {
            fqn.split_once(" (")
                .map_or(fqn.as_str(), |(symbol, _)| symbol)
        } else {
            fqn.as_str()
        };
        let library = param("library")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| self.library(fqn, symbol));
        let snippet = self.snippet(file, line).or_else(|| {
            // Some emitters have the real source text, e.g. a Rust macro span.
            // Legacy location-only values are not snippets.
            param("snippet").filter(|text| {
                !text.starts_with("// Location:")
                    && location(text).is_none()
                    && !text.trim().is_empty()
            })
        })?;
        render(&code, fqn, &library, &snippet)
    }

    fn library(&self, fqn: &str, symbol: bool) -> String {
        let owner = fqn.split('#').next().unwrap_or(fqn);
        let canonical = owner.replace('$', ".");
        if let Some(class) = self
            .declarations
            .iter()
            .find(|class| class.name == canonical || class.binary_name == owner)
        {
            return match &class.declaration.origin {
                DeclarationOrigin::Source { .. } => "application".into(),
                DeclarationOrigin::Platform => format!("Java {}", self.release),
                DeclarationOrigin::Classpath { entry } => library_entry(Path::new(entry)),
            };
        }
        if let Some(classes) = self.classes {
            // An adapter may diagnose a runtime-only class, e.g. the H2 driver.
            let binary = std::iter::successors(Some(owner.to_owned()), |name| {
                let (outer, inner) = name.rsplit_once('.')?;
                Some(format!("{outer}${inner}"))
            });
            for candidate in binary {
                if let Some(entry) = classes.get(&candidate) {
                    return library_entry(Path::new(entry));
                }
            }
        }
        // A language construct or setting does not name a classpath API.
        if symbol && owner.starts_with("java.") {
            format!("Java {}", self.release)
        } else if symbol {
            "unidentified dependency".into()
        } else {
            "application".into()
        }
    }

    fn snippet(&self, file: &str, line: usize) -> Option<String> {
        if let Some(resource) = self.resources.iter().find(|r| r.origin == file) {
            return read_line(resource.bytes.as_slice(), line);
        }
        let file = Path::new(file);
        // HIR locations are relative to the Java source root, while packed
        // resource locations are project-relative. Do not follow paths outside
        // this project or read generated/third-party files for a diagnostic.
        let allowed = [
            self.root.join("src/main/java"),
            self.root.join("src/main/resources"),
        ];
        for base in allowed.iter().map(|path| path.as_path()).chain([self.root]) {
            if let Ok(path) = base.join(file).canonicalize()
                && allowed.iter().any(|base| path.starts_with(base))
                && path.is_file()
                && let Ok(input) = File::open(path)
                && let Some(text) = read_line(input, line)
            {
                return Some(text);
            }
        }
        None
    }

    pub fn rewrite(&self, stderr: &str) -> String {
        let mut out = String::with_capacity(stderr.len());
        let mut site = None;
        for row in stderr.split_inclusive('\n') {
            let line = row.trim_end_matches(['\r', '\n']);
            let diagnostic = line
                .split_once(" unsupported ")
                .filter(|(prefix, _)| prefix.split_whitespace().last().is_some_and(valid_code));
            if let Some((_, detail)) = diagnostic {
                // `what` can also contain ` at `; the emitter appends the site.
                site = detail
                    .rsplit_once(" at ")
                    .and_then(|(_, site)| location(site));
            }
            if let Some((file, number)) = site
                && let Some(start) = line.find(FORM)
            {
                let end = line[start..]
                    .find(char::is_whitespace)
                    .map_or(line.len(), |len| start + len);
                let end = line[..end].trim_end_matches([')', ']', '`']).len();
                let url = self.url(&line[start..end], file, number, false);
                out.push_str(&row[..start]);
                out.push_str(url.as_deref().unwrap_or(super::NO_LINK));
                out.push_str(&row[end..]);
                site = None;
                continue;
            }
            if diagnostic.is_none() {
                site = None;
            }
            out.push_str(row);
        }
        out
    }
}

fn valid_code(code: &str) -> bool {
    code.strip_prefix("UF")
        .is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn location(text: &str) -> Option<(&str, usize)> {
    let (file, line) = text.rsplit_once(':')?;
    Some((file, line.parse().ok()?))
}

fn read_line(input: impl Read, line: usize) -> Option<String> {
    let mut reader = BufReader::new(input);
    let mut text = Vec::new();
    for _ in 1..line {
        if reader.skip_until(b'\n').ok()? == 0 {
            return None;
        }
    }
    if line == 0
        || reader
            .take(URL_LIMIT as u64)
            .read_until(b'\n', &mut text)
            .ok()?
            == 0
    {
        return None;
    }
    // At a bounded read's edge, discard a partial UTF-8 character, not bytes from
    // the middle of the source. Strip line endings but preserve indentation.
    let text = match std::str::from_utf8(&text) {
        Ok(text) => text,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&text[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    let text = text.trim_end_matches(['\r', '\n']);
    (!text.trim().is_empty()).then(|| text.to_owned())
}

fn library_entry(path: &Path) -> String {
    let parts: Vec<_> = path.iter().filter_map(|p| p.to_str()).collect();
    if let Some(cache) = parts.iter().rposition(|part| *part == "files-2.1")
        && let [group, artifact, version, _, jar] = &parts[cache + 1..]
        && jar.ends_with(".jar")
    {
        return format!("{group}:{artifact}:{version}");
    }
    if let Some(cache) = parts.iter().rposition(|part| *part == "repository")
        && let [group @ .., artifact, version, jar] = &parts[cache + 1..]
        && !group.is_empty()
        && jar.ends_with(".jar")
        && jar.starts_with(&format!("{artifact}-"))
    {
        return format!("{}:{artifact}:{version}", group.join("."));
    }
    // A manually supplied JAR or classes directory need not have Maven coordinates.
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("classpath")
        .into()
}

fn render(code: &str, fqn: &str, library: &str, snippet: &str) -> Option<String> {
    if fqn.is_empty() || library.is_empty() || snippet.trim().is_empty() {
        return None;
    }
    let mut out = format!("{FORM}&uf-code={code}&library=");
    encode(&mut out, library, URL_LIMIT);
    out.push_str("&fqn=");
    encode(&mut out, fqn, URL_LIMIT);
    // Never truncate the dependency or symbol into a different identity. In the
    // exceptional case they cannot fit, leave the original diagnostic intact.
    let remaining = URL_LIMIT.checked_sub(out.len() + "&title=&snippet=".len() + 12)?;
    out.push_str("&title=");
    encode(&mut out, &format!("{code} {fqn}"), remaining.min(220));
    out.push_str("&snippet=");
    let remaining = URL_LIMIT - out.len();
    encode(&mut out, snippet, remaining);
    Some(out)
}

fn encode(out: &mut String, text: &str, budget: usize) {
    use std::fmt::Write as _;
    let limit = out.len() + budget;
    let unescaped = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    for c in text.chars() {
        let mut utf8 = [0; 4];
        let bytes = c.encode_utf8(&mut utf8).as_bytes();
        if out.len()
            + bytes
                .iter()
                .map(|&b| if unescaped(b) { 1 } else { 3 })
                .sum::<usize>()
            > limit
        {
            break;
        }
        for &b in bytes {
            if unescaped(b) {
                out.push(char::from(b));
            } else {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
}

fn decode(input: &str) -> Option<String> {
    let mut result = Vec::with_capacity(input.len());
    let mut bytes = input.bytes();
    let hex = |b| char::from(b).to_digit(16).map(|d| d as u8);
    while let Some(byte) = bytes.next() {
        result.push(match byte {
            b'%' => (hex(bytes.next()?)? << 4) | hex(bytes.next()?)?,
            b'+' => b' ',
            b => b,
        });
    }
    String::from_utf8(result).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_identity_and_valid_utf8_fit_the_request_budget() {
        let symbol = format!(
            "example.Outer.Inner#method({})",
            "java.lang.String,".repeat(60)
        );
        let source = "    String value = \"漢字 + &\";".repeat(1_000);
        let url = render("UF0001", &symbol, "group:artifact:1.2.3", &source).unwrap();
        let (before, snippet) = url.rsplit_once("&snippet=").unwrap();
        let fqn = before
            .split_once("&fqn=")
            .unwrap()
            .1
            .split('&')
            .next()
            .unwrap();
        let snippet = decode(snippet).unwrap();
        assert_eq!(decode(fqn).as_deref(), Some(symbol.as_str()));
        assert!(url.len() <= URL_LIMIT);
        assert!(!snippet.trim().is_empty() && source.starts_with(&snippet));
        assert!(render("UF0001", &"a".repeat(URL_LIMIT), "Application", "actual").is_none());
    }

    #[test]
    fn runtime_preflight_uses_jar_owner_and_does_not_lose_colons_in_locations() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let file = "java/with space:part.sql";
        let source = Resource {
            path: "schema.sql".into(),
            origin: file.into(),
            bytes: b"-- comment\r\nCREATE SEQUENCE test;\r\n".to_vec(),
        };
        let classes = BTreeMap::from([("org.h2.Driver".to_owned(), "/home/test/.gradle/caches/modules-2/files-2.1/com.h2database/h2/2.5.252/hash/h2-2.5.252.jar".into())]);
        let links = IssueLinks {
            root: &root,
            release: 17,
            declarations: &[],
            classes: Some(&classes),
            resources: &[source],
        };
        let diagnostic = format!(
            "prefix\nUF0300 unsupported H2 CREATE SEQUENCE at {file}:2\n{FORM}&fqn=org.h2.Driver&uf-code=UF0300&labels=do-not-set\nsuffix\n"
        );
        let result = links.rewrite(&diagnostic);
        assert!(result.contains(&format!(
            "UF0300 unsupported H2 CREATE SEQUENCE at {file}:2\n"
        )));
        assert!(result.contains("&library=com.h2database%3Ah2%3A2.5.252&fqn=org.h2.Driver"));
        assert!(result.contains("&snippet=CREATE%20SEQUENCE%20test%3B\nsuffix\n"));
        assert!(!result.contains("labels="));
    }

    #[test]
    fn a_location_without_source_does_not_become_a_report_snippet() {
        let root = tempfile::tempdir().unwrap();
        let links = IssueLinks {
            root: root.path(),
            release: 17,
            declarations: &[],
            classes: None,
            resources: &[],
        };
        let diagnostic = format!(
            "UF0002 unsupported configuration at <runtime>:1\n{FORM}&fqn=configuration&uf-code=UF0002&snippet=%2F%2F%20Location%3A%20runtime%3A1"
        );
        let result = links.rewrite(&diagnostic);
        assert_eq!(
            result,
            format!(
                "UF0002 unsupported configuration at <runtime>:1\n{}",
                super::super::NO_LINK
            )
        );
    }
}
