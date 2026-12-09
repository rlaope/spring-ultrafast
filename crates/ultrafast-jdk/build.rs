fn main() {
    #[cfg(feature = "jdk-case-data")]
    export_jdk_data();
}

#[cfg(feature = "jdk-case-data")]
fn export_jdk_data() {
    use std::{env, path::PathBuf, process::Command};

    let source = "build/ExportJdkData.java";
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    println!("cargo:rerun-if-env-changed=PATH");
    let java = env::var_os("JAVA_HOME").map_or_else(
        || PathBuf::from("java"),
        |home| {
            let home = PathBuf::from(home);
            println!("cargo:rerun-if-changed={}", home.join("release").display());
            home.join("bin").join("java")
        },
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let status = Command::new(&java)
        .args(["--source", "17", source])
        .arg(out.join("case_table.rs"))
        .status()
        .unwrap_or_else(|error| panic!("could not launch {}: {error}", java.display()));
    assert!(
        status.success(),
        "OpenJDK case data export failed: {status}"
    );
}
