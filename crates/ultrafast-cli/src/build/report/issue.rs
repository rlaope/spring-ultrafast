//! Render issue links where the build still has the original application inputs.
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};
use ultrafast_javac::hir::{ClassDeclaration, DeclarationOrigin};
use ultrafast_translate::Resource;

const FORM: &str =
    "https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml";
// Leave headroom under common 2 KiB request-line limits as well as GitHub's limit.
const URL_LIMIT: usize = 2_000;
// One percent-encoded UTF-8 scalar takes at most 12 bytes.
const MIN_SNIPPET_BUDGET: usize = 12;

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
        let snippet = self.snippet(file, line, &code).or_else(|| {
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

    fn snippet(&self, file: &str, line: usize, code: &str) -> Option<String> {
        if let Some(resource) = self.resources.iter().find(|r| r.origin == file) {
            return read_line(resource.bytes.as_slice(), line, LineEndings::Lf);
        }
        let file = Path::new(file);
        // Use the logical source name for Java diagnostics. H2 counts only LF
        // and accepts disk scripts with any extension.
        let endings = if code != "UF0300" && file.extension().is_some_and(|ext| ext == "java") {
            LineEndings::Java
        } else {
            LineEndings::Lf
        };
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
                && let Ok(input) = File::open(&path)
                && let Some(text) = read_line(input, line, endings)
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

#[derive(Clone, Copy)]
enum LineEndings {
    Java,
    Lf,
}

impl LineEndings {
    fn ends_line(self, byte: u8) -> bool {
        byte == b'\n' || (matches!(self, Self::Java) && byte == b'\r')
    }
}

fn skip_source_line(reader: &mut impl BufRead, endings: LineEndings) -> io::Result<bool> {
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(false);
        }
        if let Some(end) = chunk.iter().position(|&b| endings.ends_line(b)) {
            let cr = chunk[end] == b'\r';
            reader.consume(end + 1);
            // javac counts CR, LF and CRLF as one line ending, even when
            // the two bytes of a CRLF fall in separate buffer fills.
            if cr && reader.fill_buf()?.first() == Some(&b'\n') {
                reader.consume(1);
            }
            return Ok(true);
        }
        let len = chunk.len();
        reader.consume(len);
    }
}

fn read_line(input: impl Read, line: usize, endings: LineEndings) -> Option<String> {
    if line == 0 {
        return None;
    }
    let mut reader = BufReader::new(input);
    for _ in 1..line {
        if !skip_source_line(&mut reader, endings).ok()? {
            return None;
        }
    }
    let mut bytes = Vec::with_capacity(URL_LIMIT);
    let mut skipped_indentation = false;
    loop {
        let room = URL_LIMIT - bytes.len();
        let read = reader
            .by_ref()
            .take(room as u64)
            .read_until(b'\n', &mut bytes)
            .ok()?;
        let end = bytes.iter().position(|&b| endings.ends_line(b));
        let at_boundary = read == room && end.is_none();
        let prefix = &bytes[..end.unwrap_or(bytes.len())];
        let prefix = if matches!(endings, LineEndings::Lf) && !at_boundary {
            prefix.strip_suffix(b"\r").unwrap_or(prefix)
        } else {
            prefix
        };
        let source = match std::str::from_utf8(prefix) {
            Ok(text) => text,
            Err(e) if at_boundary && e.error_len().is_none() => {
                std::str::from_utf8(&prefix[..e.valid_up_to()]).ok()?
            }
            Err(_) => return None,
        };
        let trimmed = source.trim_start();
        let indentation = source.len() - trimmed.len();
        if !at_boundary || indentation == 0 {
            let excerpt = if skipped_indentation { trimmed } else { source };
            return (!trimmed.is_empty()).then(|| excerpt.to_owned());
        }
        // Free room spent on indentation, including a full whitespace chunk.
        // Retain all bytes after it, even a split UTF-8 character.
        bytes.drain(..indentation);
        skipped_indentation = true;
    }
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
    let trimmed = snippet.trim_start();
    if fqn.is_empty() || library.is_empty() || trimmed.is_empty() {
        return None;
    }
    // Never truncate the dependency or symbol into a different identity. In the
    // exceptional case they cannot fit, leave the original diagnostic intact.
    let identity_limit = URL_LIMIT - "&title=&snippet=".len() - MIN_SNIPPET_BUDGET;
    let mut out = format!("{FORM}&uf-code={code}&library=");
    let budget = identity_limit.checked_sub(out.len() + "&fqn=".len())?;
    if encode(&mut out, library, budget) != library.len() {
        return None;
    }
    out.push_str("&fqn=");
    let budget = identity_limit - out.len();
    if encode(&mut out, fqn, budget) != fqn.len() {
        return None;
    }
    let remaining = identity_limit - out.len();
    out.push_str("&title=");
    encode(&mut out, &format!("{code} {fqn}"), remaining.min(220));
    out.push_str("&snippet=");
    let start = out.len();
    let budget = URL_LIMIT - start;
    let written = encode(&mut out, snippet, budget);
    // Keep ordinary indentation unless it takes all the room available for code.
    if snippet[..written].trim_start().is_empty() {
        out.truncate(start);
        encode(&mut out, trimmed, budget);
    }
    Some(out)
}

fn encode(out: &mut String, text: &str, budget: usize) -> usize {
    use std::fmt::Write as _;
    let limit = out.len() + budget;
    let unescaped = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    for (offset, c) in text.char_indices() {
        let mut utf8 = [0; 4];
        let bytes = c.encode_utf8(&mut utf8).as_bytes();
        if out.len()
            + bytes
                .iter()
                .map(|&b| if unescaped(b) { 1 } else { 3 })
                .sum::<usize>()
            > limit
        {
            return offset;
        }
        for &b in bytes {
            if unescaped(b) {
                out.push(char::from(b));
            } else {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    text.len()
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
    fn snippet_budget_prefers_source_to_indentation() {
        let source = format!("{}漢 + & %", " ".repeat(700));
        let url = render("UF0002", "construct", "application", &source).unwrap();
        assert!(url.len() <= URL_LIMIT);
        assert!(url.ends_with("&snippet=%E6%BC%A2%20%2B%20%26%20%25"));
    }

    #[test]
    fn url_budget_reserves_a_complete_source_character_and_preserves_identity() {
        let code = "UF0001";
        let library = "group:artifact:1.2.3";
        let fixed = render(code, "a", library, "💡").unwrap();
        let (before_title, _) = fixed.split_once("&title=").unwrap();
        let available = URL_LIMIT - before_title.len() - "&title=&snippet=".len() - 12;
        let symbol = "a".repeat(available + 1);
        let url = render(code, &symbol, library, "      💡").unwrap();
        assert_eq!(url.len(), URL_LIMIT);
        assert!(url.ends_with(&format!("&fqn={symbol}&title=&snippet=%F0%9F%92%A1")));
        assert!(url.contains("&library=group%3Aartifact%3A1.2.3&"));
        assert!(render(code, &format!("{symbol}a"), library, "💡").is_none());
        assert!(render(code, &symbol, &format!("{library}a"), "💡").is_none());
    }

    #[test]
    fn issue_link_reads_past_indentation_on_the_diagnostic_line() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let java = root.join("src/main/java");
        std::fs::create_dir_all(&java).unwrap();
        let links = IssueLinks {
            root: &root,
            release: 17,
            declarations: &[],
            classes: None,
            resources: &[],
        };
        let diagnostic_url = format!("{FORM}&fqn=native%20method&uf-code=UF0002");
        for indentation in [
            " ".repeat(URL_LIMIT - 1),
            " ".repeat(URL_LIMIT),
            "\u{3000}".repeat(URL_LIMIT),
        ] {
            std::fs::write(
                java.join("Launch.java"),
                format!("class Launch {{ // before\r\n{indentation}static native int 漢();\r\n}} // after\r\n"),
            )
            .unwrap();
            let url = links.url(&diagnostic_url, "Launch.java", 2, false).unwrap();
            assert!(url.len() <= URL_LIMIT);
            assert_eq!(
                decode(url.rsplit_once("&snippet=").unwrap().1).as_deref(),
                Some("static native int 漢();")
            );
            assert!(!url.contains("Launch.java"), "{url}");
        }
    }

    #[test]
    fn source_excerpt_counts_cr_lf_and_crlf_as_single_line_endings() {
        for input in [
            "class Launch {\r    static native int f();\r}",
            "class Launch {\n    static native int f();\n}",
            "class Launch {\r\n    static native int f();\r\n}",
        ] {
            assert_eq!(
                read_line(input.as_bytes(), 2, LineEndings::Java).as_deref(),
                Some("    static native int f();")
            );
            assert_eq!(
                read_line(input.as_bytes(), 3, LineEndings::Java).as_deref(),
                Some("}")
            );
        }
        let mixed = format!("{}\r\nsecond\rthird\nfourth", "x".repeat(8_191));
        assert_eq!(
            read_line(mixed.as_bytes(), 2, LineEndings::Java).as_deref(),
            Some("second")
        );
        assert_eq!(
            read_line(mixed.as_bytes(), 3, LineEndings::Java).as_deref(),
            Some("third")
        );
        assert_eq!(
            read_line(mixed.as_bytes(), 4, LineEndings::Java).as_deref(),
            Some("fourth")
        );
    }

    #[cfg(unix)]
    #[test]
    fn java_issue_excerpt_counts_cr_through_symlinked_source_root() {
        use clap::Parser as _;

        let root = tempfile::tempdir().unwrap();
        let main = root.path().join("src/main");
        let source = main.join("resources/java-src");
        std::fs::create_dir_all(&source).unwrap();
        std::os::unix::fs::symlink(&source, main.join("java")).unwrap();
        std::fs::write(
            source.join("Launch.java"),
            "class Launch {\r    static native int f();\r}\r",
        )
        .unwrap();
        let args = crate::build::Args::parse_from([
            "build",
            "--java",
            root.path().to_str().unwrap(),
            "--check-only",
        ]);
        let result = crate::build::run(args).unwrap_err().to_string();
        assert!(
            result.contains("UF0002 unsupported construct native method at Launch.java:2"),
            "{result}"
        );
        assert!(
            result.ends_with("&snippet=%20%20%20%20static%20native%20int%20f%28%29%3B"),
            "{result}"
        );
    }

    #[test]
    fn blank_diagnostic_line_does_not_include_next_line() {
        for ending in ["\r\n", "\n", "\r"] {
            let source = format!("before\r\n{}{ending}after\r\n", " ".repeat(URL_LIMIT * 5));
            assert_eq!(read_line(source.as_bytes(), 2, LineEndings::Java), None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn issue_link_cannot_read_from_outside_the_source_roots() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let java = root.join("src/main/java");
        std::fs::create_dir_all(&java).unwrap();
        let other = root.join("Other.java");
        std::fs::write(&other, format!("{}private_text", " ".repeat(URL_LIMIT))).unwrap();
        std::os::unix::fs::symlink(&other, java.join("Linked.java")).unwrap();
        let links = IssueLinks {
            root: &root,
            release: 17,
            declarations: &[],
            classes: None,
            resources: &[],
        };
        let url = format!("{FORM}&fqn=native%20method&uf-code=UF0002");
        for file in [
            "Linked.java",
            "../../../Other.java",
            other.to_str().unwrap(),
        ] {
            assert!(links.url(&url, file, 1, false).is_none(), "{file}");
        }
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
    fn h2_issue_excerpt_matches_lf_line_numbers() {
        let file = "src/main/resources/schema.sql";
        let source = Resource {
            path: "schema.sql".into(),
            origin: file.into(),
            bytes: b"/* before\rmiddle */\nCREATE SEQUENCE test;\n".to_vec(),
        };
        let root = tempfile::tempdir().unwrap();
        let links = IssueLinks {
            root: root.path(),
            release: 17,
            declarations: &[],
            classes: None,
            resources: &[source],
        };
        let diagnostic = format!(
            "UF0300 unsupported H2 CREATE SEQUENCE at {file}:2\n{FORM}&fqn=org.h2.Driver&uf-code=UF0300\n"
        );
        let result = links.rewrite(&diagnostic);
        assert!(
            result.ends_with("&snippet=CREATE%20SEQUENCE%20test%3B\n"),
            "{result}"
        );
    }

    #[test]
    fn h2_disk_issue_excerpt_counts_only_lf_inside_java_root() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let java = root.join("src/main/java");
        std::fs::create_dir_all(&java).unwrap();
        let file = java.join("schema.sql");
        std::fs::write(&file, b"/* before\rmiddle */\nCREATE SEQUENCE test;\n").unwrap();
        let links = IssueLinks {
            root: &root,
            release: 17,
            declarations: &[],
            classes: None,
            resources: &[],
        };
        let diagnostic = format!(
            "UF0300 unsupported H2 CREATE SEQUENCE at {}:2\n{FORM}&fqn=org.h2.Driver&uf-code=UF0300\n",
            file.display()
        );
        let result = links.rewrite(&diagnostic);
        assert!(
            result.ends_with("&snippet=CREATE%20SEQUENCE%20test%3B\n"),
            "{result}"
        );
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
