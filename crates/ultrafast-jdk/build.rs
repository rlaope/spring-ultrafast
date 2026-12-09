fn main() {
    #[cfg(feature = "jdk-case-data")]
    export("case", "case_table.rs");
    #[cfg(feature = "jdk-full-case")]
    export("full-case", "full_case_table.rs");
    #[cfg(feature = "jdk-formatter-data")]
    export("formatter", "formatter_table.rs");
    #[cfg(feature = "jdk-hash-data")]
    export("hash", "hash_sizing.rs");
    #[cfg(feature = "jdk-regex-data")]
    export("regex", "regex_table.rs");
    #[cfg(feature = "jdk-sort-data")]
    export("sort", "sort_null_links.rs");
    #[cfg(feature = "jdk-zone-data")]
    export("zone", "zone_table.rs");
}

#[cfg(any(
    feature = "jdk-case-data",
    feature = "jdk-formatter-data",
    feature = "jdk-full-case",
    feature = "jdk-hash-data",
    feature = "jdk-regex-data",
    feature = "jdk-sort-data",
    feature = "jdk-zone-data"
))]
fn export(mode: &str, filename: &str) {
    use std::{env, path::PathBuf, process::Command};

    let source = match mode {
        "full-case" => "build/ExportCaseData.java",
        "formatter" => "build/ExportFormatData.java",
        "regex" => "build/ExportRegexData.java",
        _ => "build/ExportJdkData.java",
    };
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    println!("cargo:rerun-if-env-changed=PATH");
    let java = env::var_os("JAVA_HOME").map_or_else(
        || {
            env::var_os("PATH")
                .and_then(|path| {
                    env::split_paths(&path)
                        .map(|dir| dir.join("java"))
                        .find(|binary| binary.is_file())
                })
                .unwrap_or_else(|| PathBuf::from("java"))
        },
        |home| PathBuf::from(home).join("bin").join("java"),
    );
    if let Ok(binary) = java.canonicalize() {
        println!("cargo:rerun-if-changed={}", java.display());
        println!("cargo:rerun-if-changed={}", binary.display());
        if let Some(home) = binary.parent().and_then(std::path::Path::parent) {
            for file in ["release", "lib/modules", "lib/tzdb.dat"] {
                let path = home.join(file);
                if path.is_file() {
                    println!("cargo:rerun-if-changed={}", path.display());
                }
            }
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let mut command = Command::new(&java);
    if mode == "full-case" {
        for name in ["java.lang", "sun.text", "sun.util.locale"] {
            command.arg(format!("--add-opens=java.base/{name}=ALL-UNNAMED"));
        }
        for variable in [
            "JAVA_TOOL_OPTIONS",
            "JDK_JAVA_OPTIONS",
            "_JAVA_OPTIONS",
            "LC_ALL",
            "LC_CTYPE",
            "LANG",
        ] {
            println!("cargo:rerun-if-env-changed={variable}");
        }
    }
    if mode == "regex" {
        for name in [
            "java.lang",
            "java.util.regex",
            "jdk.internal.util.regex",
            "jdk.internal.icu.lang",
        ] {
            command.arg(format!("--add-opens=java.base/{name}=ALL-UNNAMED"));
        }
    }
    if mode == "formatter" {
        println!("cargo:rerun-if-env-changed=JAVA_TOOL_OPTIONS");
        println!("cargo:rerun-if-env-changed=JDK_JAVA_OPTIONS");
        println!("cargo:rerun-if-env-changed=_JAVA_OPTIONS");
    }
    command.args(["--source", "17", source]);
    if !matches!(mode, "full-case" | "formatter" | "regex") {
        command.arg(mode);
    }
    let status = command
        .arg(out.join(filename))
        .status()
        .unwrap_or_else(|error| panic!("could not launch {}: {error}", java.display()));
    assert!(
        status.success(),
        "OpenJDK {mode} data export failed: {status}"
    );
}
