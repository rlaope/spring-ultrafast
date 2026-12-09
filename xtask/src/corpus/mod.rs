//! Run reproducible probes against pinned, unchanged Java source trees.

mod smoke;

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Component, Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
use ultrafast_javac::{Frontend, classpath::Classpath, java_sources};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum BuildTool {
    Maven,
    Gradle,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct App {
    id: String,
    repo: String,
    commit: String,
    project: PathBuf,
    build_tool: BuildTool,
    boot: String,
    java: u8,
    license: String,
    license_file: PathBuf,
    profile: String,
    smoke_urls: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    apps: Vec<App>,
}

fn relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::CurDir | Component::Normal(_)))
}

fn valid_smoke_url(url: &str) -> bool {
    url.starts_with('/')
        && !url.starts_with("//")
        && !url.contains(['#', '\\'])
        && url.bytes().all(|byte| byte.is_ascii_graphic())
}

fn load_manifest(path: &Path) -> Result<Vec<App>> {
    let mut manifest: Manifest = toml::from_str(&fs::read_to_string(path)?)?;
    let mut ids = BTreeSet::new();
    for app in &manifest.apps {
        let repo = app
            .repo
            .strip_prefix("https://github.com/")
            .and_then(|repo| repo.split_once('/'));
        let github_part = |part: &str| {
            !part.is_empty()
                && !matches!(part, "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        if app.id.is_empty()
            || !app
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || !ids.insert(&app.id)
            || !repo.is_some_and(|(owner, name)| github_part(owner) && github_part(name))
            || app.commit.len() != 40
            || !app
                .commit
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !relative(&app.project)
            || !relative(&app.license_file)
            || !matches!(app.boot.split('.').next(), Some("3" | "4"))
            || !(17..=25).contains(&app.java)
            || app.license.is_empty()
            || app.profile.is_empty()
            || !app.smoke_urls.iter().all(|url| valid_smoke_url(url))
        {
            return Err(format!("invalid or duplicate corpus entry: {}", app.id).into());
        }
    }
    if manifest.apps.is_empty() {
        return Err("the corpus is empty".into());
    }
    manifest.apps.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(manifest.apps)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    CheckoutError,
    ClasspathError,
    FrontendError,
    FrontendResolved,
    NativeCheckError,
    NativeUnsupported,
    NativeCheckPassed,
}

#[derive(Debug, Deserialize, Serialize)]
struct Row {
    #[serde(flatten)]
    app: App,
    status: Status,
    sources: Option<usize>,
    resolved_references: Option<usize>,
    unsupported: Option<BTreeMap<String, usize>>,
    detail: Option<String>,
    smoke: smoke::Smoke,
}

#[derive(Deserialize, Serialize)]
struct Dashboard {
    schema: u8,
    unsupported: Option<BTreeMap<String, usize>>,
    apps: Vec<Row>,
}

fn execute(command: &mut Command) -> std::result::Result<Output, String> {
    command
        .output()
        .map_err(|error| format!("{}: {error}", command.get_program().to_string_lossy()))
}

fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn checked(command: &mut Command) -> std::result::Result<Output, String> {
    let output = execute(command)?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(text(&output))
    }
}

fn checkout(app: &App, dir: &Path) -> std::result::Result<PathBuf, String> {
    let git = || {
        let mut git = Command::new("git");
        git.current_dir(dir).env("GIT_TERMINAL_PROMPT", "0");
        git
    };
    // Fetch only this commit. Never fall back to the default branch or its history.
    checked(git().args(["init", "--quiet"]))?;
    checked(git().args([
        "-c",
        "protocol.file.allow=never",
        "fetch",
        "--quiet",
        "--depth=1",
        "--no-tags",
        &app.repo,
        &app.commit,
    ]))?;
    checked(git().args([
        "-c",
        "advice.detachedHead=false",
        "checkout",
        "--quiet",
        "--detach",
        "FETCH_HEAD",
    ]))?;
    let head = checked(git().args(["rev-parse", "HEAD"]))?;
    if String::from_utf8_lossy(&head.stdout).trim() != app.commit {
        return Err("checkout revision does not match the corpus pin".into());
    }
    let license = dir
        .join(&app.license_file)
        .canonicalize()
        .map_err(|error| format!("license file: {error}"))?;
    if !license.starts_with(dir) || !license.is_file() {
        return Err("license file is not inside the checkout".into());
    }
    let project = dir
        .join(&app.project)
        .canonicalize()
        .map_err(|error| format!("project directory: {error}"))?;
    if !project.starts_with(dir) || !project.is_dir() {
        return Err("project directory is not inside the checkout".into());
    }
    Ok(project)
}

fn cli(root: &Path) -> Result<Option<PathBuf>> {
    if let Some(path) = std::env::var_os("ULTRAFAST_CORPUS_CLI") {
        let path = std::path::absolute(path)?;
        let output = checked(Command::new(&path).args(["build", "--help"]))?;
        if !text(&output).contains("--check-only") {
            return Err("ULTRAFAST_CORPUS_CLI does not advertise `build --check-only`".into());
        }
        return Ok(Some(path));
    }
    for path in [
        root.join("target/debug/ultrafast"),
        root.join("target/release/ultrafast"),
        PathBuf::from("ultrafast"),
    ] {
        if execute(Command::new(&path).args(["build", "--help"]))
            .is_ok_and(|output| output.status.success() && text(&output).contains("--check-only"))
        {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn unsupported(report: &str) -> BTreeMap<String, usize> {
    let mut symbols = BTreeMap::new();
    for line in report.lines() {
        let line = line.trim().strip_prefix("error: ").unwrap_or(line.trim());
        if let Some((code, rest)) = line.split_once(" unsupported ")
            && code == "UF0001"
            && let Some((symbol, _)) = rest.rsplit_once(" at ")
            && !symbol.is_empty()
        {
            *symbols.entry(symbol.to_owned()).or_default() += 1;
        }
    }
    symbols
}

impl Row {
    fn error(&mut self, status: Status, msg: &str, checkout: &Path) {
        self.status = status;
        self.detail = Some(message(msg, checkout));
    }
}

fn message(msg: &str, checkout: &Path) -> String {
    msg.replace(checkout.to_string_lossy().as_ref(), "<checkout>")
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("https://github.com/rlaope/spring-ultrafast/issues/new?")
                && !line.starts_with("[INFO]")
        })
        .take(9)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(1500)
        .collect()
}

fn probe(app: &App, work: &Path, cli: Option<&Path>) -> Result<Row> {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("{}-", app.id))
        .tempdir_in(work)?;
    let dir = scratch.path();
    // Keep generated native inputs outside the pinned source tree. Upstream
    // build checks (such as PetClinic's NoHttp lint) can scan the whole checkout.
    let source = dir.join("source");
    fs::create_dir(&source)?;
    let mut row = Row {
        app: app.clone(),
        status: Status::CheckoutError,
        sources: None,
        resolved_references: None,
        unsupported: None,
        detail: None,
        smoke: smoke::Smoke::NotRun,
    };
    let project = match checkout(app, &source) {
        Ok(project) => project,
        Err(error) => {
            row.error(Status::CheckoutError, &error, dir);
            return Ok(row);
        }
    };
    if let Some(cli) = cli {
        let output = execute(Command::new(cli).current_dir(&project).args([
            "build",
            "--java",
            ".",
            "--java-release",
            &app.java.to_string(),
            "--check-only",
        ]));
        match output {
            Ok(output) => {
                let report = text(&output);
                let symbols = unsupported(&report);
                row.unsupported = Some(symbols.clone());
                if !symbols.is_empty() {
                    row.error(Status::NativeUnsupported, &report, dir);
                } else if output.status.success() {
                    row.status = Status::NativeCheckPassed;
                    row.smoke = smoke::run(app, cli, &project, dir);
                } else {
                    row.error(Status::NativeCheckError, &report, dir);
                }
            }
            Err(error) => row.error(Status::NativeCheckError, &error, dir),
        }
    } else {
        let cp = match app.build_tool {
            BuildTool::Maven => Classpath::maven(&project),
            BuildTool::Gradle => Classpath::gradle(&project, ":"),
        };
        match cp {
            Ok(cp) => {
                let source_root = project.join("src/main/java");
                match java_sources(&source_root) {
                    Ok(files) if !files.is_empty() => {
                        row.sources = Some(files.len());
                        match Frontend::new(app.java).analyze(&source_root, &files, cp.entries()) {
                            Ok(program) if program.stats().unresolved == 0 => {
                                row.status = Status::FrontendResolved;
                                row.resolved_references = Some(program.stats().resolved);
                            }
                            Ok(_) => row.error(
                                Status::FrontendError,
                                "unresolved names in exported HIR",
                                dir,
                            ),
                            Err(error) => row.error(Status::FrontendError, &error.to_string(), dir),
                        }
                    }
                    Ok(_) => row.error(
                        Status::FrontendError,
                        "no Java sources in src/main/java",
                        dir,
                    ),
                    Err(error) => row.error(Status::FrontendError, &error.to_string(), dir),
                }
            }
            Err(error) => row.error(Status::ClasspathError, &error.to_string(), dir),
        }
    }
    scratch.close()?;
    Ok(row)
}

fn dashboard(apps: Vec<Row>) -> Dashboard {
    let mut all = None;
    for symbols in apps.iter().filter_map(|row| row.unsupported.as_ref()) {
        let counts: &mut BTreeMap<_, _> = all.get_or_insert_with(BTreeMap::new);
        for (symbol, count) in symbols {
            *counts.entry(symbol.clone()).or_default() += count;
        }
    }
    Dashboard {
        schema: 1,
        unsupported: all,
        apps,
    }
}

fn cell(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('|', "&#124;")
        .replace('`', "&#96;")
        .replace('\n', "<br>")
}

fn markdown(dashboard: &Dashboard) -> String {
    let mut out = String::from(
        "# Spring Boot app corpus\n\nGenerated by `cargo xtask corpus` from [apps.toml](apps.toml). Machine-readable results: [dashboard.json](dashboard.json).\n\nJava attribution does not measure translation support. Native check success does not prove a binary built or matched Java; only smoke results compare HTTP responses. See the [runner notes](README.md).\n\n",
    );
    let count = |status| {
        dashboard
            .apps
            .iter()
            .filter(|row| row.status == status)
            .count()
    };
    writeln!(out, "**{} apps measured** · {} Java front-end resolved · {} native checks passed · {} smoke matches.\n", dashboard.apps.len(), count(Status::FrontendResolved), count(Status::NativeCheckPassed), dashboard.apps.iter().filter(|row| matches!(row.smoke, smoke::Smoke::Matched { .. })).count()).unwrap();
    out.push_str("| App | Boot | Build | Status | Java files | Resolved references | Smoke |\n| --- | --- | --- | --- | ---: | ---: | --- |\n");
    let metric = |number: Option<usize>| number.map_or_else(|| "—".into(), |n| n.to_string());
    for row in &dashboard.apps {
        let app = &row.app;
        writeln!(
            out,
            "| [{}]({}/tree/{}) | {} | {:?} | `{}` | {} | {} | {} |",
            app.id,
            app.repo,
            app.commit,
            app.boot,
            app.build_tool,
            serde_json::to_value(row.status).unwrap().as_str().unwrap(),
            metric(row.sources),
            metric(row.resolved_references),
            row.smoke.label()
        )
        .unwrap();
    }
    out.push_str("\n## Unsupported API diagnostics\n\n");
    match &dashboard.unsupported {
        None => out.push_str("Not measured: no native check produced a report.\n"),
        Some(symbols) if symbols.is_empty() => out.push_str(
            "No `UF0001` diagnostics were emitted in the observed native check reports.\n",
        ),
        Some(symbols) => {
            out.push_str("Observed `UF0001` occurrences only. A fail-fast translator may not report every missing API.\n\n| Symbol | Occurrences |\n| --- | ---: |\n");
            let mut entries = symbols.iter().collect::<Vec<_>>();
            entries.sort_by(|(a, ac), (b, bc)| bc.cmp(ac).then_with(|| a.cmp(b)));
            for (symbol, count) in entries {
                writeln!(out, "| {} | {} |", cell(symbol), count).unwrap();
            }
        }
    }
    out
}

pub fn run(root: &Path, selected: Option<&str>) -> Result<bool> {
    let root = root.canonicalize()?;
    let corpus = root.join("corpus");
    let apps = load_manifest(&corpus.join("apps.toml"))?;
    let indices: Vec<_> = apps
        .iter()
        .enumerate()
        .filter_map(|(idx, app)| selected.is_none_or(|id| app.id == id).then_some(idx))
        .collect();
    if indices.is_empty() {
        return Err(format!("unknown corpus app: {}", selected.unwrap_or_default()).into());
    }
    let json_path = corpus.join("dashboard.json");
    let mut previous: BTreeMap<_, _> = if selected.is_some() && json_path.exists() {
        let old: Dashboard = serde_json::from_slice(&fs::read(&json_path)?)?;
        if old.schema != 1 {
            return Err("unsupported dashboard schema; run the entire corpus".into());
        }
        old.apps
            .into_iter()
            .map(|row| (row.app.id.clone(), row))
            .collect()
    } else {
        BTreeMap::new()
    };
    let work = std::env::var_os("ULTRAFAST_CORPUS_WORK_DIR")
        .map_or_else(|| root.join("target/corpus"), PathBuf::from);
    fs::create_dir_all(&work)?;
    let work = work.canonicalize()?;
    let cli = cli(&root)?;
    eprintln!(
        "Corpus mode: {}",
        if cli.is_some() {
            "native check"
        } else {
            "Java front-end only (no build --check-only CLI)"
        }
    );
    let jobs = std::env::var("ULTRAFAST_CORPUS_JOBS")
        .map_or(Ok(2usize), |value| value.parse::<usize>())?;
    if !(1..=8).contains(&jobs) {
        return Err("ULTRAFAST_CORPUS_JOBS must be between 1 and 8".into());
    }
    let next = AtomicUsize::new(0);
    let rows = thread::scope(|scope| {
        let handles: Vec<_> = (0..jobs.min(indices.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut rows = Vec::new();
                    while let Some(&idx) = indices.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let row = probe(&apps[idx], &work, cli.as_deref())?;
                        eprintln!("{}: {:?} ({})", row.app.id, row.status, row.smoke.label());
                        rows.push(row);
                    }
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(rows)
                })
            })
            .collect();
        let mut rows = Vec::new();
        for handle in handles {
            let group = handle
                .join()
                .map_err(|_| "corpus worker panicked")?
                .map_err(|error| error.to_string())?;
            rows.extend(group);
        }
        Ok::<_, String>(rows)
    })?;
    for row in rows {
        previous.insert(row.app.id.clone(), row);
    }
    let dashboard = dashboard(
        apps.iter()
            .filter_map(|app| previous.remove(&app.id).filter(|row| row.app == *app))
            .collect(),
    );
    let write = |name, data: &str| -> Result<()> {
        use std::io::Write;
        let mut file = tempfile::NamedTempFile::new_in(&corpus)?;
        file.write_all(data.as_bytes())?;
        file.persist(corpus.join(name))?;
        Ok(())
    };
    write(
        "dashboard.json",
        &(serde_json::to_string_pretty(&dashboard)? + "\n"),
    )?;
    write("dashboard.md", &markdown(&dashboard))?;
    println!(
        "Wrote corpus/dashboard.md and corpus/dashboard.json ({} apps)",
        dashboard.apps.len()
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_mapping_diagnostics_and_counts_occurrences() {
        let output = "error: UF0001 unsupported org.Spring#call() at App.java:13\nUF0101 unsupported javac error at App.java:1\nUF0001 unsupported org.Spring#call() at App.java:14\nUF0001 unsupported java.X at App.java:20";
        assert_eq!(
            unsupported(output),
            BTreeMap::from([("java.X".into(), 1), ("org.Spring#call()".into(), 2)])
        );
        assert_eq!(dashboard(Vec::new()).unsupported, None);
    }

    #[test]
    fn validates_local_smoke_paths() {
        assert!(valid_smoke_url("/api/articles?limit=1"));
        for url in [
            "https://example.org/",
            "//example.org/",
            "/abc\\def",
            "/path#fragment",
            "/path with spaces",
        ] {
            assert!(!valid_smoke_url(url), "{url}");
        }
    }

    #[test]
    fn checked_in_manifest_has_thirty_pins_and_both_build_tools() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/apps.toml");
        let apps = load_manifest(&path).unwrap();
        assert_eq!(apps.len(), 30);
        for tool in [BuildTool::Maven, BuildTool::Gradle] {
            assert!(apps.iter().any(|app| app.build_tool == tool));
        }
        for version in ["3.", "4."] {
            assert!(apps.iter().any(|app| app.boot.starts_with(version)));
        }
    }
}
