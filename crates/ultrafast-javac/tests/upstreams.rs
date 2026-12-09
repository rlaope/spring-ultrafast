use std::{env, fmt::Write, fs, path::PathBuf};
use ultrafast_javac::{
    Frontend,
    classpath::Classpath,
    hir::{Node, Unit},
};

fn project(variable: &str) -> PathBuf {
    env::var_os(variable)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{variable} must name a checkout of the pinned upstream project"))
}

fn dump(node: &Node, role: &str, depth: usize, out: &mut String) {
    write!(
        out,
        "{:depth$}{role} {} @{}:{}",
        "", node.kind, node.span.line, node.span.column
    )
    .unwrap();
    if let Some(name) = &node.name {
        write!(out, " {name}").unwrap();
    }
    if let Some(ty) = &node.ty {
        write!(out, " :{ty}").unwrap();
    }
    if let Some(symbol) = &node.symbol {
        write!(out, " ->{}", symbol.id).unwrap();
    }
    for symbol in &node.alternatives {
        write!(out, " |{}", symbol.id).unwrap();
    }
    if let Some(constant) = &node.constant {
        write!(out, " ={}:{:?}", constant.kind, constant.value).unwrap();
    }
    for (key, value) in &node.properties {
        write!(out, " {key}:{value}").unwrap();
    }
    writeln!(out).unwrap();
    for child in &node.children {
        dump(&child.node, &child.role, depth + 2, out);
    }
}

fn snapshot(unit: &Unit) -> String {
    let mut result = format!("{}\n", unit.path);
    dump(&unit.tree, "Root", 0, &mut result);
    result
}

#[test]
fn java_25_syntax_and_types() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/java");
    let program = Frontend::new(25)
        .analyze(&root, &[root.join("ModernProbe.java")], &[])
        .unwrap();
    let nodes: Vec<_> = program.units[0].tree.walk().collect();
    for kind in ["RECORD", "DECONSTRUCTION_PATTERN", "SWITCH_EXPRESSION"] {
        assert!(nodes.iter().any(|node| node.kind == kind), "missing {kind}");
    }
    assert!(
        nodes
            .iter()
            .any(|node| node.constant.as_ref().is_some_and(|c| c.value == "big\n"))
    );
    assert!(
        nodes
            .iter()
            .any(|node| node.name.as_deref() == Some("radius")
                && node.reference
                && node.ty.as_deref() == Some("int"))
    );
    assert!(nodes.iter().any(|node| {
        node.symbol
            .as_ref()
            .is_some_and(|s| s.id == "java.util.List#of(java.lang.Object)")
    }));
    assert_eq!(program.stats().unresolved, 0);
}

#[test]
fn unchanged_petclinic_and_realworld_resolve_every_name() {
    let petclinic = project("ULTRAFAST_PETCLINIC");
    let realworld = project("ULTRAFAST_REALWORLD");
    let petclinic_cp = Classpath::maven(&petclinic).unwrap();
    assert!(!petclinic_cp.entries().is_empty());
    let petclinic = Frontend::new(17)
        .analyze_project(&petclinic, petclinic_cp.entries())
        .unwrap();
    let stats = petclinic.stats();
    println!(
        "PetClinic: {} files, {} resolved, {} unresolved",
        stats.units, stats.resolved, stats.unresolved
    );
    assert_eq!(
        (stats.units, stats.resolved, stats.unresolved),
        (30, 2566, 0)
    );

    let realworld_cp = Classpath::gradle(&realworld, ":").unwrap();
    assert!(!realworld_cp.entries().is_empty());
    let realworld = Frontend::new(25)
        .analyze_project(&realworld, realworld_cp.entries())
        .unwrap();
    let stats = realworld.stats();
    println!(
        "RealWorld: {} files, {} resolved, {} unresolved",
        stats.units, stats.resolved, stats.unresolved
    );
    assert_eq!(
        (stats.units, stats.resolved, stats.unresolved),
        (55, 5163, 0)
    );

    for (file, golden) in [
        ("model/BaseEntity.java", "BaseEntity.hir"),
        ("owner/Pet.java", "Pet.hir"),
        ("owner/Owner.java", "Owner.hir"),
    ] {
        let unit = petclinic
            .units
            .iter()
            .find(|unit| unit.path.ends_with(file))
            .unwrap();
        let actual = snapshot(unit);
        let golden_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(golden);
        assert_eq!(actual, fs::read_to_string(golden_path).unwrap(), "{file}");
        println!("PetClinic golden: {file}");
    }
}
