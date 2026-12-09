//! Compat ledger: counts Spring's own JUnit tests per module and tracks which
//! ones have been ported to Rust (see `compat/README.md`).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, String>;

/// Per-module numbers written to `compat/compat.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleStats {
    pub total: u64,
    pub ported_passing: u64,
    pub ported_failing: u64,
    pub not_applicable: u64,
}

// ---------------------------------------------------------------- totals

/// Counts test methods in one Java/Kotlin source text.
///
/// Rule: a line whose first token is `@Test`, `@ParameterizedTest`,
/// `@TestFactory` or `@RepeatedTest` (word boundary, so `@TestFactory` is not
/// also an `@Test`). Annotations written inline with the method (`@Test void x()`)
/// count too because only the line start is inspected.
pub fn count_tests_in_source(src: &str) -> u64 {
    count_annotations(src, FRAMEWORK_ANNOTATIONS)
}

const PROJECT_ANNOTATIONS: &[&str] = &["@Test", "@ParameterizedTest", "@TestFactory"];
const FRAMEWORK_ANNOTATIONS: &[&str] = &[
    "@Test",
    "@ParameterizedTest",
    "@TestFactory",
    "@RepeatedTest",
];

fn count_annotations(src: &str, annotations: &[&str]) -> u64 {
    src.lines()
        .filter(|line| {
            let t = line.trim_start();
            annotations.iter().any(|a| {
                t.strip_prefix(a).is_some_and(|rest| {
                    !rest
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_')
                })
            })
        })
        .count() as u64
}

fn count_dir(dir: &Path, count_source: fn(&str) -> u64) -> Result<u64> {
    let mut n = 0;
    let rd = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in rd {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            n += count_dir(&path, count_source)?;
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("java" | "kt")
        ) {
            let bytes = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            n += count_source(&String::from_utf8_lossy(&bytes));
        }
    }
    Ok(n)
}

/// Counts tests for every `spring-*` module directory under `spring_src`.
pub fn compute_totals(spring_src: &Path) -> Result<BTreeMap<String, u64>> {
    let mut out = BTreeMap::new();
    let rd = fs::read_dir(spring_src).map_err(|e| format!("{}: {e}", spring_src.display()))?;
    for entry in rd {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let test_dir = path.join("src").join("test");
        // A module without `src/test` (spring-instrument) is listed with 0 tests.
        if name.starts_with("spring-") && path.is_dir() {
            let n = if test_dir.is_dir() {
                count_dir(&test_dir, count_tests_in_source)?
            } else {
                0
            };
            out.insert(name, n);
        }
    }
    if out.is_empty() {
        return Err(format!(
            "no spring-*/src/test directories under {}",
            spring_src.display()
        ));
    }
    Ok(out)
}

/// Counts the ledger modules in a named upstream checkout.
fn project_totals(project: &str, src: &Path) -> Result<BTreeMap<String, u64>> {
    let modules: &[(&str, &[&str])] = match project {
        "spring-framework" => return compute_totals(src),
        "spring-boot" => &[
            ("spring-boot", &["core/spring-boot"]),
            (
                "spring-boot-autoconfigure",
                &["core/spring-boot-autoconfigure"],
            ),
            ("spring-boot-actuator", &["module/spring-boot-actuator"]),
        ],
        "spring-security" => &[
            ("spring-security-core", &["core"]),
            ("spring-security-web", &["web"]),
            ("spring-security-config", &["config"]),
        ],
        "spring-data-jpa" => &[("spring-data-jpa", &["spring-data-jpa"])],
        "spring-data-commons" => &[("spring-data-commons", &[""])],
        "thymeleaf" => &[(
            "thymeleaf",
            &[
                "tests/thymeleaf-tests-core",
                "tests/thymeleaf-tests-spring5",
                "tests/thymeleaf-tests-spring6",
                "tests/thymeleaf-tests-springsecurity5",
                "tests/thymeleaf-tests-springsecurity6",
            ],
        )],
        _ => return Err(format!("unknown upstream project `{project}`")),
    };
    modules
        .iter()
        .map(|&(module, dirs)| {
            let mut count = 0;
            for dir in dirs {
                let test_dir = src.join(dir).join("src/test");
                count += count_dir(&test_dir, |text| {
                    count_annotations(text, PROJECT_ANNOTATIONS)
                })?;
            }
            if count == 0 {
                return Err(format!(
                    "no test annotations for `{module}` under {}",
                    src.display()
                ));
            }
            Ok((module.to_owned(), count))
        })
        .collect()
}

/// Refreshes the supplied projects without dropping totals for other checkouts.
pub fn totals_command(root: &Path, projects: &[(String, PathBuf)]) -> Result<bool> {
    let path = root.join("compat/totals.json");
    let mut totals = match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("totals.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut seen = std::collections::HashSet::new();
    let mut updated = BTreeMap::new();
    for (project, src) in projects {
        if !seen.insert(project) {
            return Err(format!("duplicate upstream project `{project}`"));
        }
        for (module, count) in project_totals(project, src)? {
            if updated.insert(module.clone(), count).is_some() {
                return Err(format!("multiple upstream projects provide `{module}`"));
            }
        }
    }
    totals.extend(updated);
    let json = to_pretty(&totals)?;
    write_file(&path, &json)?;
    println!("| module | tests |\n|---|---:|");
    for (m, n) in &totals {
        println!("| {m} | {n} |");
    }
    println!(
        "| **{} modules** | **{}** |",
        totals.len(),
        totals.values().sum::<u64>()
    );
    Ok(true)
}

// ---------------------------------------------------------------- ledger

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Ported,
    NotApplicable,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub spring: String,
    pub rust: Option<String>,
    pub status: Status,
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LedgerFile {
    #[serde(default)]
    test: Vec<Entry>,
}

/// A parsed `rust = "<crate>::<test-binary>::<fn>"` locator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustRef {
    pub krate: String,
    pub bin: String,
    pub name: String,
}

pub fn parse_rust_ref(s: &str) -> Result<RustRef> {
    let mut it = s.splitn(3, "::");
    match (it.next(), it.next(), it.next()) {
        (Some(c), Some(b), Some(n)) if !c.is_empty() && !b.is_empty() && !n.is_empty() => {
            Ok(RustRef {
                krate: c.replace('_', "-"),
                bin: b.to_string(),
                name: n.to_string(),
            })
        }
        _ => Err(format!(
            "bad rust locator `{s}` (want <crate>::<test-binary>::<fn>)"
        )),
    }
}

/// Parses one ledger file and validates every entry.
pub fn parse_ledger(module: &str, text: &str) -> Result<Vec<Entry>> {
    let file: LedgerFile = toml::from_str(text).map_err(|e| format!("{module}.toml: {e}"))?;
    let mut seen = std::collections::HashSet::new();
    for e in &file.test {
        if !e.spring.contains('#') {
            return Err(format!(
                "{module}: spring `{}` must look like pkg.Class#method",
                e.spring
            ));
        }
        if !seen.insert(e.spring.clone()) {
            return Err(format!("{module}: duplicate ledger entry `{}`", e.spring));
        }
        match e.status {
            Status::Ported => {
                let r = e.rust.as_deref().ok_or_else(|| {
                    format!(
                        "{module}: ported entry `{}` needs a `rust` locator",
                        e.spring
                    )
                })?;
                parse_rust_ref(r)?;
            }
            Status::NotApplicable => {
                if e.reason.as_deref().is_none_or(|r| r.trim().is_empty()) {
                    return Err(format!(
                        "{module}: not-applicable entry `{}` needs a `reason`",
                        e.spring
                    ));
                }
            }
        }
    }
    Ok(file.test)
}

/// Loads every `compat/mapping/*.toml`, keyed by Spring module name.
pub fn load_ledgers(root: &Path) -> Result<BTreeMap<String, Vec<Entry>>> {
    let dir = root.join("compat/mapping");
    let mut out = BTreeMap::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let module = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.insert(module.clone(), parse_ledger(&module, &text)?);
    }
    Ok(out)
}

// ---------------------------------------------------------------- libtest

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Failed,
    Ignored,
}

/// Parses `cargo test` output. Keys are `(test-binary, libtest name)`.
///
/// The binary comes from the `Running tests/<bin>.rs` header cargo prints before each
/// binary; unit tests of `src/lib.rs` use `lib`, `src/main.rs` uses `main`, other
/// `src/**/<x>.rs` binaries use `<x>`, doc tests use `doctest`.
pub fn parse_libtest(output: &str) -> HashMap<(String, String), Outcome> {
    let mut map = HashMap::new();
    let mut bin = String::new();
    for line in output.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Running ") {
            let unit = rest.starts_with("unittests ");
            let rest = rest.strip_prefix("unittests ").unwrap_or(rest);
            let path = rest.split_whitespace().next().unwrap_or("");
            let file = Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            bin = match (unit, file) {
                (true, "lib") => "lib".to_string(),
                (true, "main") => "main".to_string(),
                (_, f) => f.to_string(),
            };
        } else if t.starts_with("Doc-tests ") {
            bin = "doctest".to_string();
        } else if let Some(rest) = t.strip_prefix("test ")
            && let Some((name, res)) = rest.rsplit_once(" ... ")
        {
            let outcome = if res == "ok" {
                Outcome::Ok
            } else if res.starts_with("FAILED") {
                Outcome::Failed
            } else if res.starts_with("ignored") {
                Outcome::Ignored
            } else {
                continue;
            };
            map.insert((bin.clone(), name.trim().to_string()), outcome);
        }
    }
    map
}

// ---------------------------------------------------------------- compute

/// Result of one ledger evaluation.
#[derive(Debug, Default)]
pub struct Report {
    pub stats: BTreeMap<String, ModuleStats>,
    /// Human-readable problems: missing/failing/ignored tests.
    pub problems: Vec<String>,
}

/// Evaluates ledgers against test output. `run_crate` returns the combined
/// stdout+stderr of `cargo test -p <crate>`.
pub fn evaluate(
    totals: &BTreeMap<String, u64>,
    ledgers: &BTreeMap<String, Vec<Entry>>,
    run_crate: &mut dyn FnMut(&str) -> Result<String>,
) -> Result<Report> {
    for (module, entries) in ledgers {
        if !entries.is_empty() && !totals.contains_key(module) {
            return Err(format!(
                "ledger `{module}.toml` has no entry in compat/totals.json"
            ));
        }
    }
    let mut outputs: HashMap<String, HashMap<(String, String), Outcome>> = HashMap::new();
    let mut report = Report::default();
    for (module, total) in totals {
        let mut s = ModuleStats {
            total: *total,
            ..Default::default()
        };
        for e in ledgers.get(module).map(Vec::as_slice).unwrap_or(&[]) {
            if e.status == Status::NotApplicable {
                s.not_applicable += 1;
                continue;
            }
            let r = parse_rust_ref(e.rust.as_deref().unwrap_or(""))?;
            if !outputs.contains_key(&r.krate) {
                let out = run_crate(&r.krate)?;
                outputs.insert(r.krate.clone(), parse_libtest(&out));
            }
            match outputs[&r.krate].get(&(r.bin.clone(), r.name.clone())) {
                Some(Outcome::Ok) => s.ported_passing += 1,
                other => {
                    s.ported_failing += 1;
                    let why = match other {
                        Some(Outcome::Failed) => "failed",
                        Some(Outcome::Ignored) => "ignored",
                        _ => "missing (not found in cargo test output)",
                    };
                    report.problems.push(format!(
                        "{module}: {} -> {} {why}",
                        e.spring,
                        e.rust.as_deref().unwrap_or("")
                    ));
                }
            }
        }
        report.stats.insert(module.clone(), s);
    }
    Ok(report)
}

pub fn markdown_table(stats: &BTreeMap<String, ModuleStats>) -> String {
    let mut s = String::from(
        "| Spring module | total | ported (passing) | ported (failing) | not applicable | ported % |\n|---|---:|---:|---:|---:|---:|\n",
    );
    let mut sum = ModuleStats::default();
    for (m, v) in stats {
        s += &row(m, v);
        sum.total += v.total;
        sum.ported_passing += v.ported_passing;
        sum.ported_failing += v.ported_failing;
        sum.not_applicable += v.not_applicable;
    }
    s += &row("**total**", &sum);
    s
}

fn row(name: &str, v: &ModuleStats) -> String {
    let pct = if v.total == 0 {
        0.0
    } else {
        v.ported_passing as f64 * 100.0 / v.total as f64
    };
    format!(
        "| {name} | {} | {} | {} | {} | {pct:.1}% |\n",
        v.total, v.ported_passing, v.ported_failing, v.not_applicable
    )
}

fn to_pretty<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string_pretty(v)
        .map(|s| s + "\n")
        .map_err(|e| e.to_string())
}

fn write_file(path: &Path, text: &str) -> Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
}

/// Runs `cargo test -p <krate>` with stderr merged into stdout, so the `Running <bin>`
/// headers (stderr) stay interleaved with the `test ... ok` lines (stdout).
fn cargo_test(root: &Path, krate: &str) -> Result<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new("sh")
        .current_dir(root)
        .arg("-c")
        .arg(r#"exec "$0" test --color never -p "$1" --no-fail-fast 2>&1"#)
        .arg(cargo)
        .arg(krate)
        .output()
        .map_err(|e| format!("spawn cargo test -p {krate}: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Core of `cargo xtask compat` with an injectable test runner. Returns `Ok(true)` when
/// everything is consistent.
pub fn compat_with(
    root: &Path,
    check: bool,
    run_crate: &mut dyn FnMut(&str) -> Result<String>,
) -> Result<bool> {
    let totals_path = root.join("compat/totals.json");
    let totals_text = fs::read_to_string(&totals_path).map_err(|e| {
        format!(
            "{}: {e} (run `cargo xtask compat totals --spring-src <path>`)",
            totals_path.display()
        )
    })?;
    let totals: BTreeMap<String, u64> =
        serde_json::from_str(&totals_text).map_err(|e| format!("totals.json: {e}"))?;
    let ledgers = load_ledgers(root)?;
    let report = evaluate(&totals, &ledgers, run_crate)?;
    let json = to_pretty(&report.stats)?;
    println!("{}", markdown_table(&report.stats));
    let mut ok = true;
    for p in &report.problems {
        eprintln!("ledger problem: {p}");
        ok = false;
    }
    let out_path = root.join("compat/compat.json");
    if check {
        match fs::read_to_string(&out_path) {
            Ok(old) if old == json => {}
            _ => {
                eprintln!("compat/compat.json is stale; run `cargo xtask compat` and commit it");
                ok = false;
            }
        }
    } else {
        write_file(&out_path, &json)?;
    }
    Ok(ok)
}

pub fn compat_command(root: &Path, check: bool) -> Result<bool> {
    let root: PathBuf = root.to_path_buf();
    let r = root.clone();
    compat_with(&root, check, &mut move |c| cargo_test(&r, c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_annotations_with_word_boundary() {
        let src = "  @Test\n  void a() {}\n@TestFactory\n@ParameterizedTest(name=\"x\")\n@RepeatedTest(3)\n// @Test\n  @TestInstance(X)\n@Test void b() {}\n";
        assert_eq!(count_tests_in_source(src), 5);
    }

    #[test]
    fn rust_ref_parsing() {
        let r = parse_rust_ref("ultrafast_tx::tx_tests::a::b").unwrap();
        assert_eq!(
            (r.krate.as_str(), r.bin.as_str(), r.name.as_str()),
            ("ultrafast-tx", "tx_tests", "a::b")
        );
        assert!(parse_rust_ref("only::two").is_err());
    }

    #[test]
    fn ledger_validation() {
        let ok = "[[test]]\nspring='a.B#c'\nrust='x::y::z'\nstatus='ported'\n[[test]]\nspring='a.B#d'\nstatus='not-applicable'\nreason='reflection'\n";
        assert_eq!(parse_ledger("m", ok).unwrap().len(), 2);
        let no_reason = "[[test]]\nspring='a.B#d'\nstatus='not-applicable'\n";
        assert!(parse_ledger("m", no_reason).unwrap_err().contains("reason"));
        let no_rust = "[[test]]\nspring='a.B#d'\nstatus='ported'\n";
        assert!(parse_ledger("m", no_rust).is_err());
        let dup = "[[test]]\nspring='a.B#c'\nrust='x::y::z'\nstatus='ported'\n[[test]]\nspring='a.B#c'\nrust='x::y::z'\nstatus='ported'\n";
        assert!(parse_ledger("m", dup).unwrap_err().contains("duplicate"));
        assert!(
            parse_ledger(
                "m",
                "[[test]]\nspring='nohash'\nstatus='ported'\nrust='a::b::c'\n"
            )
            .is_err()
        );
    }

    const OUT: &str = "\
   Compiling x v0.0.1
     Running unittests src/lib.rs (target/debug/deps/x-abc)

running 2 tests
test inner::unit_ok ... ok
test unit_bad ... FAILED

     Running tests/it.rs (target/debug/deps/it-abc)

running 3 tests
test good ... ok
test skipped ... ignored, because reasons
test bad ... FAILED
   Doc-tests x

running 1 test
test src/lib.rs - (line 1) ... ok
";

    #[test]
    fn libtest_parsing() {
        let m = parse_libtest(OUT);
        let k = |b: &str, n: &str| m.get(&(b.to_string(), n.to_string())).copied();
        assert_eq!(k("lib", "inner::unit_ok"), Some(Outcome::Ok));
        assert_eq!(k("lib", "unit_bad"), Some(Outcome::Failed));
        assert_eq!(k("it", "good"), Some(Outcome::Ok));
        assert_eq!(k("it", "skipped"), Some(Outcome::Ignored));
        assert_eq!(k("it", "bad"), Some(Outcome::Failed));
        assert_eq!(k("doctest", "src/lib.rs - (line 1)"), Some(Outcome::Ok));
        assert_eq!(k("it", "nope"), None);
    }

    #[test]
    fn evaluate_counts_everything() {
        let totals = BTreeMap::from([("spring-x".to_string(), 10u64), ("spring-y".to_string(), 5)]);
        let toml = "\
[[test]]\nspring='a.A#ok'\nrust='x::it::good'\nstatus='ported'\n\
[[test]]\nspring='a.A#bad'\nrust='x::it::bad'\nstatus='ported'\n\
[[test]]\nspring='a.A#skip'\nrust='x::it::skipped'\nstatus='ported'\n\
[[test]]\nspring='a.A#gone'\nrust='x::it::gone'\nstatus='ported'\n\
[[test]]\nspring='a.A#refl'\nstatus='not-applicable'\nreason='reflection'\n";
        let ledgers = BTreeMap::from([(
            "spring-x".to_string(),
            parse_ledger("spring-x", toml).unwrap(),
        )]);
        let mut calls = 0;
        let rep = evaluate(&totals, &ledgers, &mut |c| {
            assert_eq!(c, "x");
            calls += 1;
            Ok(OUT.to_string())
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(
            rep.stats["spring-x"],
            ModuleStats {
                total: 10,
                ported_passing: 1,
                ported_failing: 3,
                not_applicable: 1
            }
        );
        assert_eq!(
            rep.stats["spring-y"],
            ModuleStats {
                total: 5,
                ..Default::default()
            }
        );
        assert_eq!(rep.problems.len(), 3);
        let table = markdown_table(&rep.stats);
        assert!(table.contains("| spring-x | 10 | 1 | 3 | 1 | 10.0% |"));
        assert!(table.contains("| **total** | 15 |"));
    }

    #[test]
    fn nonempty_ledger_without_totals_is_an_error() {
        let entries = parse_ledger(
            "spring-z",
            "[[test]]\nspring='a.A#refl'\nstatus='not-applicable'\nreason='reflection'\n",
        )
        .unwrap();
        let ledgers = BTreeMap::from([("spring-z".to_string(), entries)]);
        let err = evaluate(&BTreeMap::new(), &ledgers, &mut |_| Ok(String::new())).unwrap_err();
        assert!(err.contains("spring-z.toml` has no entry"));
    }
}
