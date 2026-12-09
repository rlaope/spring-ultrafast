use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use ultrafast_javac::Frontend;
use ultrafast_translate::{Registry, generate};

fn checked(command: &mut Command) -> Output {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{command:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn java(tool: &str) -> Command {
    env::var_os("JAVA_HOME").map_or_else(
        || Command::new(tool),
        |home| Command::new(PathBuf::from(home).join("bin").join(tool)),
    )
}

// Same real javac/JVM, attributed HIR, bound registry and generated Cargo
// execution as the translator's tests/adapter.rs; no Java/Rust test doubles.
fn golden(class: &str) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.parent().unwrap().parent().unwrap();
    let fixtures = here.join("tests/java");
    let source = fixtures.join(format!("{class}.java"));
    let scratch = tempfile::Builder::new()
        .prefix("jdk-golden-")
        .tempdir()
        .unwrap();
    checked(
        java("javac")
            .args(["--release", "17", "-d"])
            .arg(scratch.path())
            .arg(&source),
    );
    let jvm = checked(java("java").arg("-cp").arg(scratch.path()).arg(class));
    assert!(!jvm.stdout.is_empty());
    let program = Frontend::new(17)
        .analyze(&fixtures, &[source], &[])
        .unwrap();
    let mut registry = Registry::standard();
    let mappings = root.join("mappings/jdk");
    registry.extend_directory(&mappings).unwrap();
    registry.bind_package("ultrafast-jdk", here).unwrap();
    let generated = generate(&program, &registry).unwrap_or_else(|diagnostics| {
        panic!("{class} lowering failed:\n{diagnostics:#?}");
    });
    let workspace = scratch.path().join("gen");
    generated.write(&workspace, Some(class)).unwrap();
    // Share compiled dependencies without letting these generated packages
    // reuse the wrong `ultrafast-generated` fingerprint or executable.
    let name = format!(
        "{}-{}",
        scratch.path().file_name().unwrap().to_str().unwrap(),
        class.to_ascii_lowercase()
    );
    let manifest = workspace.join("Cargo.toml");
    let generated_manifest = fs::read_to_string(&manifest).unwrap();
    let old_name = "name = \"ultrafast-generated\"\n";
    assert_eq!(generated_manifest.matches(old_name).count(), 1);
    let renamed = generated_manifest.replacen(old_name, &format!("name = {name:?}\n"), 1);
    fs::write(
        manifest,
        format!("{renamed}\n[lib]\nname = \"ultrafast_generated\"\n"),
    )
    .unwrap();
    let target = env::var_os("CARGO_TARGET_DIR").map_or_else(
        || root.join("target/ultrafast-gen"),
        |path| PathBuf::from(path).join("ultrafast-gen"),
    );
    let native = checked(
        Command::new(env!("CARGO"))
            .current_dir(workspace)
            .args(["run", "--offline", "--quiet", "--target-dir"])
            .arg(target)
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_BUILD_JOBS", "3"),
    );
    assert!(
        native.stdout == jvm.stdout,
        "{class} JVM/native stdout differs:\nJVM:\n{}\nNative:\n{}",
        String::from_utf8_lossy(&jvm.stdout),
        String::from_utf8_lossy(&native.stdout)
    );
    println!("{class}: JVM/native stdout matches");
}

#[test]
fn java_regex_uses_live_utf16_matcher_state() {
    golden("RegexProbe");
}

#[test]
fn base64_matches_openjdk() {
    golden("Base64Probe");
}

#[test]
fn lang_matches_openjdk() {
    golden("LangProbe");
}

#[test]
fn utf8_matches_openjdk() {
    golden("CharsetProbe");
}

#[test]
fn java_time_matches_openjdk() {
    golden("TimeProbe");
}

#[test]
fn locale_matches_openjdk() {
    golden("LocaleProbe");
}

#[test]
fn case_matches_openjdk() {
    golden("CaseProbe");
}

#[test]
fn full_case_matches_openjdk() {
    golden("FullCaseProbe");
}

#[test]
fn zones_match_openjdk() {
    golden("ZoneProbe");
}

#[test]
fn math_matches_openjdk() {
    golden("MathProbe");
}

#[test]
fn atomics_match_openjdk() {
    golden("AtomicProbe");
}

#[test]
fn date_pattern_matches_openjdk() {
    golden("DateFormatProbe");
}

#[test]
fn optional_matches_openjdk() {
    golden("OptionalProbe");
}

#[test]
fn objects_match_openjdk() {
    golden("ObjectsProbe");
}

#[test]
fn lists_match_openjdk() {
    golden("ListProbe");
}

#[test]
fn comparator_matches_openjdk() {
    golden("ComparatorProbe");
}

#[test]
fn streams_match_openjdk() {
    golden("StreamProbe");
}

#[test]
fn hash_order_matches_openjdk() {
    golden("HashOrderProbe");
}

#[test]
fn stream_set_collector_matches_openjdk() {
    golden("SetStreamProbe");
}

#[test]
fn throwables_match_openjdk() {
    golden("ThrowableProbe");
}

#[test]
fn classes_match_openjdk() {
    golden("ClassProbe");
}

#[test]
fn string_bridge_matches_openjdk() {
    golden("StringBridgeProbe");
}

#[test]
fn singleton_sets_match_openjdk() {
    golden("SingletonProbe");
}

#[test]
fn bi_functions_match_openjdk() {
    golden("BiFunctionProbe");
}

#[test]
fn sorted_streams_match_openjdk() {
    golden("SortStreamProbe");
}

#[test]
fn linked_maps_match_openjdk() {
    golden("LinkedMapProbe");
}

#[test]
fn crypto_matches_openjdk() {
    golden("CryptoProbe");
}

#[test]
fn formatter_matches_openjdk() {
    golden("FormatterProbe");
}

#[test]
fn map_entries_match_openjdk() {
    golden("MapEntriesProbe");
}

#[test]
fn unsupported_crypto_algorithms_fail_closed() {
    assert_guard_rejects(
        "javax.crypto.Mac.getInstance",
        "javax.crypto.Mac#getInstance(java.lang.String)",
        &["args[0]", "\"HmacSHA512\"", "null"],
    );
    assert_guard_rejects(
        "java.security.MessageDigest.getInstance",
        "java.security.MessageDigest#getInstance(java.lang.String)",
        &["args[0]", "\"SHA-512\"", "null"],
    );
}

#[test]
fn unsupported_date_patterns_fail_closed() {
    assert_guard_rejects(
        "java.time.format.DateTimeFormatter.ofPattern",
        "java.time.format.DateTimeFormatter#ofPattern(java.lang.String)",
        &["args[0]", "\"dd/MM/uuuu\""],
    );
}

fn assert_guard_rejects(call: &str, symbol: &str, expressions: &[&str]) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mappings = here
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("mappings/jdk");
    let mut registry = Registry::standard();
    registry.extend_directory(&mappings).unwrap();
    registry.bind_package("ultrafast-jdk", here).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    for expression in expressions {
        let file = scratch.path().join("RejectedCall.java");
        fs::write(
            &file,
            format!("class RejectedCall {{\n    public static void main(String[] args) throws Exception {{\n\n        {call}({expression});\n    }}\n}}\n"),
        ).unwrap();
        let program = Frontend::new(17)
            .analyze(scratch.path(), &[file], &[])
            .unwrap();
        let diagnostics = generate(&program, &registry).err().unwrap();
        assert_eq!(diagnostics.len(), 1);
        let error = &diagnostics[0];
        assert_eq!(error.code(), "UF0001");
        assert_eq!(error.file, "RejectedCall.java");
        assert_eq!(error.line, 4);
        assert!(error.what.contains(symbol));
        assert!(
            error
                .issue_url()
                .starts_with("https://github.com/rlaope/spring-ultrafast/issues/new?")
        );
    }
}
