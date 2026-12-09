use std::{fs, path::Path, process::Command};
use ultrafast_javac::{Frontend, classpath::Classpath};

fn run(tool: &str, args: &[&str], root: &Path) {
    let command = std::env::var_os("JAVA_HOME").map_or_else(
        || tool.into(),
        |home| Path::new(&home).join("bin").join(tool),
    );
    let result = Command::new(command)
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{tool}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn reads_signatures_annotations_and_precedence_from_real_jar() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("Api.java"), r#"
package fixture;
import java.lang.annotation.*;
import java.util.List;
@Retention(RetentionPolicy.RUNTIME) @Target({ElementType.TYPE, ElementType.TYPE_USE, ElementType.PARAMETER})
@interface Seen { String value() default "explicit-default"; }
@interface Hidden { int[] value(); }
@Retention(RetentionPolicy.SOURCE) @interface SourceOnly {}
@Seen("class") @Hidden({1, 2}) @SourceOnly
public class Api<T extends Number> {
    public static final String CONST = "s";
    public List<@Seen("argument-type") T> bag;
    public <U> U choose(@Seen("param") List<U> values) throws java.io.IOException { return values.get(0); }
}
"#).unwrap();
    run(
        "javac",
        &[
            "--release",
            "17",
            "-parameters",
            "-d",
            "classes",
            "Api.java",
        ],
        root,
    );
    run(
        "jar",
        &["--create", "--file", "api.jar", "-C", "classes", "."],
        root,
    );
    let jar = root.join("api.jar");
    let cp = Classpath::new(vec![jar.clone(), root.join("classes")]);
    let frontend = Frontend::new(17);
    let api = cp.read_class(&frontend, "fixture.Api").unwrap().unwrap();
    assert_eq!(api.origin, jar.display().to_string());
    assert_eq!(api.binary_name, "fixture.Api");
    assert_eq!(api.major_version, 61);
    assert_eq!(api.superclass.as_deref(), Some("java.lang.Object"));
    assert_eq!(
        api.metadata.signature.as_deref(),
        Some("<T:Ljava/lang/Number;>Ljava/lang/Object;")
    );
    assert_eq!(api.metadata.annotations.len(), 2);
    let seen = api
        .metadata
        .annotations
        .iter()
        .find(|a| a.descriptor == "Lfixture/Seen;")
        .unwrap();
    assert!(seen.runtime_visible);
    assert_eq!(seen.values["value"]["value"], "class");
    let hidden = api
        .metadata
        .annotations
        .iter()
        .find(|a| a.descriptor == "Lfixture/Hidden;")
        .unwrap();
    assert!(!hidden.runtime_visible);
    assert_eq!(hidden.values["value"]["values"][1]["value"], "2");
    let bag = api.fields.iter().find(|field| field.name == "bag").unwrap();
    assert_eq!(
        bag.metadata.signature.as_deref(),
        Some("Ljava/util/List<TT;>;")
    );
    assert_eq!(
        bag.metadata.annotations[0].target.as_ref().unwrap().path,
        vec![[3, 0]]
    );
    let choose = api
        .methods
        .iter()
        .find(|method| method.name == "choose")
        .unwrap();
    assert_eq!(choose.descriptor, "(Ljava/util/List;)Ljava/lang/Object;");
    assert_eq!(
        choose.metadata.signature.as_deref(),
        Some("<U:Ljava/lang/Object;>(Ljava/util/List<TU;>;)TU;")
    );
    assert_eq!(choose.metadata.exceptions, ["java.io.IOException"]);
    assert!(
        choose
            .metadata
            .annotations
            .iter()
            .any(|a| a.parameter == Some(0))
    );
    for (name, retention) in [
        ("Seen", "RUNTIME"),
        ("Hidden", "CLASS"),
        ("SourceOnly", "SOURCE"),
    ] {
        let annotation = cp
            .read_class(&frontend, &format!("fixture.{name}"))
            .unwrap()
            .unwrap();
        assert_eq!(annotation.retention.as_deref(), Some(retention));
        if name == "Seen" {
            assert_eq!(
                annotation.methods[0]
                    .metadata
                    .annotation_default
                    .as_ref()
                    .unwrap()["value"],
                "explicit-default"
            );
        }
    }
    assert!(
        cp.read_class(&frontend, "fixture.DoesNotExist")
            .unwrap()
            .is_none()
    );
    assert!(cp.read_class(&frontend, "../escape").is_err());
    fs::write(root.join("Use.java"), "class Use { String run(fixture.Api<Integer> api) throws java.io.IOException { return api.choose(java.util.List.of(\"x\")); } }").unwrap();
    let sources = [root.join("Use.java")];
    let hir = frontend.analyze(root, &sources, cp.entries()).unwrap();
    assert!(hir.units[0].tree.walk().any(|n| {
        n.ty.as_deref() == Some("java.lang.String")
            && n.symbol
                .as_ref()
                .is_some_and(|s| s.id == "fixture.Api#choose(java.util.List)")
    }));
}
