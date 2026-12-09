use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn java(tool: &str) -> Command {
    env::var_os("JAVA_HOME").map_or_else(
        || Command::new(tool),
        |p| Command::new(PathBuf::from(p).join("bin").join(tool)),
    )
}

fn checked(cmd: &mut Command) -> Output {
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

#[test]
fn boot_preflight_rejects_bad_config_then_launches_the_translated_main() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let crate_path = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture = crate_path.join("src/build/fixtures/boot");
    let jar_root = root.join("jar-root");
    let asset = jar_root.join("META-INF/resources/webjars/oracle/asset.bin");
    fs::create_dir_all(asset.parent().unwrap()).unwrap();
    fs::write(&asset, [0xff, 0, 1, 0x0d, 0x0a]).unwrap();
    checked(
        java("javac")
            .args(["--release", "17", "-d"])
            .arg(&jar_root)
            .arg(fixture.join("BootLib.java")),
    );
    let jar = root.join("boot-fixture.jar");
    checked(
        java("jar")
            .args(["--create", "--file"])
            .arg(&jar)
            .arg("-C")
            .arg(&jar_root)
            .arg("."),
    );
    let classpath = root.join("classpath.txt");
    fs::write(&classpath, jar.as_os_str().as_encoded_bytes()).unwrap();
    let source = root.join("src/main/java");
    fs::create_dir_all(&source).unwrap();
    let java_source = source.join("Launch.java");
    fs::write(
        &java_source,
        r#"public class Launch {
    public static void main(String[] args) {
        System.out.println("before:" + args[0]);
        System.out.println(oracle.BootLib.run());
        System.out.println(oracle.BootLib.assetSize());
        System.out.println("after");
    }
}"#,
    )
    .unwrap();
    let classes = root.join("classes");
    fs::create_dir(&classes).unwrap();
    checked(
        java("javac")
            .args(["--release", "17", "-cp"])
            .arg(&jar)
            .arg("-d")
            .arg(&classes)
            .arg(&java_source),
    );
    let jvm = checked(
        java("java")
            .arg("-cp")
            .arg(env::join_paths([&jar, &classes]).unwrap())
            .args(["Launch", "boot arg"]),
    );
    let resources = root.join("src/main/resources");
    fs::create_dir_all(&resources).unwrap();
    let properties = resources.join("application.properties");
    let compile = |output: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_ultrafast"));
        cmd.args(["build", "--java"])
            .arg(root)
            .arg("--out")
            .arg(root.join(output))
            .arg("--classpath")
            .arg(&classpath)
            .arg("--mappings")
            .arg(fixture.join("mappings"))
            .arg("--adapter-crate")
            .arg(format!(
                "host-boot-fixture={}",
                fixture.join("runtime").display()
            ))
            .env(
                "CARGO_TARGET_DIR",
                crate_path.join("../../target/ultrafast-gen"),
            )
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_BUILD_JOBS", "3");
        cmd
    };
    fs::write(
        &properties,
        "# origin line\nspring.main.banner-mode=unrecognized\n",
    )
    .unwrap();
    let rejected = compile("rejected").output().unwrap();
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&rejected.stderr);
    assert!(stderr.contains("UF0100 unsupported spring.main.banner-mode must be off, console or log at src/main/resources/application.properties:2"), "{stderr}");
    let link = stderr
        .lines()
        .find(|line| line.starts_with("https://github.com/"))
        .unwrap();
    for field in [
        "template=unsupported-api.yml",
        "library=application",
        "uf-code=UF0100",
        "snippet=spring.main.banner-mode%3Dunrecognized",
    ] {
        assert!(link.contains(field), "{link}");
    }
    // The same asset hook is linked by two keys. Verify lexical order,
    // deduplication, and that its own failure prevents the Boot hook.
    let helper = fs::read_to_string(root.join("rejected/src/bin/ultrafast-preflight.rs")).unwrap();
    assert_eq!(helper.matches("host_boot_fixture::check_assets").count(), 1);
    assert!(helper.contains("&[host_boot_fixture::check_assets, host_boot_fixture::preflight]"));
    fs::write(&asset, [0]).unwrap();
    checked(
        java("jar")
            .args(["--create", "--file"])
            .arg(&jar)
            .arg("-C")
            .arg(&jar_root)
            .arg("."),
    );
    let bad_asset = compile("bad-asset").output().unwrap();
    assert!(!bad_asset.status.success());
    let bad_asset = String::from_utf8_lossy(&bad_asset.stderr);
    assert!(
        bad_asset.contains("UF0100 unsupported fixture WebJar bytes changed"),
        "{bad_asset}"
    );
    assert!(
        !bad_asset.contains("spring.main.banner-mode must be"),
        "{bad_asset}"
    );
    fs::write(&asset, [0xff, 0, 1, 0x0d, 0x0a]).unwrap();
    checked(
        java("jar")
            .args(["--create", "--file"])
            .arg(&jar)
            .arg("-C")
            .arg(&jar_root)
            .arg("."),
    );
    fs::write(&properties, "spring.main.banner-mode=off\n").unwrap();
    let success = checked(&mut compile("native"));
    let executable = String::from_utf8(success.stdout).unwrap();
    let embedded = root.join("native/resources/META-INF/resources/webjars/oracle/asset.bin");
    assert_eq!(fs::read(&embedded).unwrap(), fs::read(asset).unwrap());
    fs::remove_file(embedded).unwrap();
    let native = checked(
        Command::new(executable.trim())
            .arg("boot arg")
            .current_dir(root),
    );
    assert_eq!(native.stdout, jvm.stdout);
}
