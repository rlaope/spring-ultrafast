use std::{fs, path::Path, process::Command};
use ultrafast_javac::{Frontend, hir::Node};

fn tool(name: &str) -> Command {
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        Command::new(Path::new(&home).join("bin").join(name))
    } else {
        Command::new(name)
    }
}

fn output(command: &mut Command) -> String {
    let output = command.output().expect("a JDK is required");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn invokes(assembly: &str) -> Vec<&str> {
    assembly
        .lines()
        .filter_map(|line| {
            let symbol = line.split_once("// Method ")?.1;
            (symbol.starts_with("choose:")
                || symbol.starts_with("head:")
                || symbol.starts_with("target:")
                || symbol.starts_with("apply:"))
            .then_some(symbol)
        })
        .collect()
}

#[test]
fn attribution_matches_javac_bytecode() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/java");
    let source = root.join("JavaProbe.java");
    let tmp = tempfile::tempdir().unwrap();
    output(
        tool("javac")
            .args(["--release", "17", "-d"])
            .arg(tmp.path())
            .arg(&source),
    );
    let bytecode = output(
        tool("javap")
            .args(["-c", "-p", "-classpath"])
            .arg(tmp.path())
            .arg("JavaProbe"),
    );
    let expected = invokes(&bytecode);
    assert_eq!(expected.len(), 6, "{bytecode}");
    let program = Frontend::new(17).analyze(&root, &[source], &[]).unwrap();
    let nodes: Vec<_> = program.units[0].tree.walk().collect();
    let probe = nodes
        .iter()
        .find(|n| n.name.as_deref() == Some("probe"))
        .unwrap();
    let calls: Vec<_> = probe
        .walk()
        .filter(|n| n.kind == "METHOD_INVOCATION")
        .filter_map(|n| n.symbol.as_ref())
        .filter(|sym| sym.owner.as_deref() == Some("JavaProbe"))
        .map(|sym| format!("{}:{}", sym.name, sym.descriptor.as_ref().unwrap()))
        .collect();
    assert_eq!(calls, expected);
    let type_of = |name| {
        probe
            .walk()
            .find(|n| n.name.as_deref() == Some(name))
            .unwrap()
            .ty
            .as_deref()
    };
    for local in ["a", "b", "c", "d", "e", "f", "h"] {
        assert_eq!(type_of(local), Some("java.lang.String"), "{local}");
    }
    let calls: Vec<&Node> = probe
        .walk()
        .filter(|node| node.kind == "METHOD_INVOCATION")
        .collect();
    for method in ["head", "target", "apply"] {
        assert!(calls.iter().any(|n| {
            n.ty.as_deref() == Some("java.lang.String")
                && n.symbol
                    .as_ref()
                    .is_some_and(|s| s.name == method && s.owner.as_deref() == Some("JavaProbe"))
        }));
    }
    assert!(nodes.iter().any(|n| {
        n.name.as_deref() == Some("FOLD")
            && n.constant
                .as_ref()
                .is_some_and(|c| c.value == "UF-2147483648")
    }));
    assert!(nodes.iter().any(|n| {
        n.kind == "PLUS"
            && n.constant
                .as_ref()
                .is_some_and(|c| c.value == "-2147483648")
    }));
    assert!(nodes.iter().any(|n| {
        n.kind == "MEMBER_REFERENCE"
            && n.symbol
                .as_ref()
                .is_some_and(|s| s.descriptor.as_deref() == Some("(J)Ljava/lang/String;"))
    }));
    assert_eq!(program.stats().unresolved, 0);
}

#[test]
fn labels_bind_to_their_lexical_declarations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/java");
    let program = Frontend::new(17)
        .analyze(&root, &[root.join("Labels.java")], &[])
        .unwrap();
    let nodes: Vec<_> = program.units[0].tree.walk().collect();
    for (kind, label) in [("BREAK", "outer"), ("CONTINUE", "inner")] {
        let declaration = nodes
            .iter()
            .find(|n| n.kind == "LABELED_STATEMENT" && n.name.as_deref() == Some(label))
            .unwrap();
        let usage = nodes.iter().find(|n| n.kind == kind).unwrap();
        assert!(
            declaration.symbol.is_some(),
            "{label} declaration did not bind"
        );
        assert!(usage.reference);
        assert_eq!(usage.symbol, declaration.symbol);
    }
}

#[test]
fn invalid_source_has_no_partial_hir() {
    let tmp = tempfile::tempdir().unwrap();
    let bad = tmp.path().join("Bad.java");
    fs::write(&bad, "class Bad {\n Object value = Missing.method();\n}").unwrap();
    let err = Frontend::new(17)
        .analyze(tmp.path(), &[bad], &[])
        .unwrap_err()
        .to_string();
    assert!(err.contains("UF0101 unsupported"), "{err}");
    assert!(err.contains("&uf-code=UF0101&"), "{err}");
    assert!(err.contains("&library=Java%2017&"), "{err}");
    assert!(err.contains("Bad.java%3A2%3A"), "{err}");
    assert!(err.contains("Bad.java:2"), "{err}");
    assert!(
        err.contains("github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml"),
        "{err}"
    );
}
