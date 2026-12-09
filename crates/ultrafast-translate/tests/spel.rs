use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use ultrafast_javac::Frontend;
use ultrafast_translate::{Registry, generate};

fn checked(cmd: &mut Command) -> Output {
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}
fn java(tool: &str) -> Command {
    env::var_os("JAVA_HOME").map_or_else(
        || Command::new(tool),
        |p| Command::new(PathBuf::from(p).join("bin").join(tool)),
    )
}

#[test]
fn generated_spel_uses_getters_and_preserves_annotation_retention() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures");
    let source = fixture.join("PropertiesProbe.java");
    let scratch = tempfile::tempdir().unwrap();
    checked(
        java("javac")
            .args(["--release", "17", "-d"])
            .arg(scratch.path())
            .arg(&source),
    );
    let jvm = checked(
        java("java")
            .arg("-cp")
            .arg(scratch.path())
            .arg("PropertiesProbe"),
    );
    let program = Frontend::new(17).analyze(&fixture, &[source], &[]).unwrap();
    let generated = generate(&program, &Registry::standard()).unwrap();
    let workspace = scratch.path().join("gen");
    generated.write(&workspace, None).unwrap();
    // Link the actual native Thymeleaf renderer in the generated test driver,
    // not in the translator or the application being translated.
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(workspace.join("Cargo.toml"))
        .unwrap();
    writeln!(
        manifest,
        "ultrafast-thymeleaf = {{ path = {:?} }}",
        root.join("../ultrafast-thymeleaf")
    )
    .unwrap();
    fs::write(workspace.join("src/main.rs"), r##"
use ultrafast_expression::{SpelExpressionParser, Value};
use ultrafast_thymeleaf::{Engine, Model};
use ultrafast_generated::{ANNOTATIONS, new_host, runtime::{AnnotationValue, MemberId, Retention}, spel};
fn main() {
    let mut host = new_host().unwrap();
    let shelf = host.invoke(MemberId { class: "PropertiesProbe", name: "factory", descriptor: "()LPropertiesProbe$Shelf;" }, None, &[]).unwrap();
    let scope = spel::ViewScope::new(host).unwrap();
    let root = scope.value(shelf).unwrap();
    let parser = SpelExpressionParser::new();
    let engine = Engine::new();
    let model = Model::default().with("shelf", root.clone());
    let html = engine.render_html("entry", r#"<p th:text="${shelf.item.name}">No entry</p>"#, &model).unwrap();
    println!("{html}");
    let available = parser.parse_expression("item.available").unwrap().get_value_with_root(root.clone()).unwrap();
    let Value::Bool(available) = available else { panic!("not a Java boolean") };
    println!("{available}");
    let broken = engine.render_html("entry", r#"<p th:text="${shelf.item.broken}">No error</p>"#, &model).unwrap_err();
    assert!(broken.to_string().contains("Java getter threw PropertiesProbe.GetterFailure"), "{broken}");
    let mut host = scope.into_host().unwrap();
    let item = host.invoke(MemberId { class: "PropertiesProbe.Shelf", name: "getItem", descriptor: "()LPropertiesProbe$Item;" }, Some(shelf), &[]).unwrap();
    let name = host.invoke(MemberId { class: "PropertiesProbe.Item", name: "getName", descriptor: "()Ljava/lang/String;" }, Some(item), &[]).unwrap();
    println!("{}", String::from_utf16(host.heap().string_units(name).unwrap()).unwrap());
    let stale = parser.parse_expression("item.name").unwrap().get_value_with_root(root).unwrap_err();
    assert!(stale.to_string().contains("Java view scope expired"), "{stale}");
    let field = ANNOTATIONS.iter().filter(|site| site.target == "PropertiesProbe.Item#name").collect::<Vec<_>>();
    assert_eq!(field.len(),2);
    let label = field.iter().find(|site| site.retention == Retention::Runtime).unwrap();
    assert_eq!(label.name,"PropertiesProbe.Label");
    assert_eq!(label.arguments,&[("rank", AnnotationValue::Constant("INT", "2")), ("value",AnnotationValue::Constant("STRING", "stored"))]);
    assert!(field.iter().any(|site| site.retention == Retention::Class && site.name == "PropertiesProbe.ClassOnly"));
}
"##).unwrap();
    let target = root.join("../../target/ultrafast-gen");
    let native = checked(
        Command::new(env!("CARGO"))
            .current_dir(workspace)
            .args(["run", "--offline", "--quiet", "--target-dir"])
            .arg(target)
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_BUILD_JOBS", "3"),
    );
    assert_eq!(native.stdout, jvm.stdout);
}
