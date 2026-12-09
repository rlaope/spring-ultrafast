use std::{env, path::PathBuf};
use ultrafast_javac::{Frontend, classpath::Classpath, hir::Program};
use ultrafast_translate::{Registry, missing_symbols};

fn project(var: &str) -> PathBuf {
    env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{var} must name an untouched archive of the pinned source"))
}

fn inventory(label: &str, program: &Program, registry: &Registry, expected_units: usize) {
    let stats = program.stats();
    assert_eq!((stats.units, stats.unresolved), (expected_units, 0));
    let missing = missing_symbols(program, registry);
    println!(
        "{label}: {} files, {} references, {} distinct unsupported external symbols",
        stats.units,
        stats.resolved,
        missing.len()
    );
    for d in missing {
        println!(
            "{label}\t{:?}\t{}\t{}\t{}:{}",
            d.kind,
            d.what,
            d.descriptor.as_deref().unwrap_or("-"),
            d.file,
            d.line
        );
    }
}

#[test]
fn pinned_project_symbol_inventory() {
    let mut registry = Registry::standard();
    if let Some(path) = env::var_os("ULTRAFAST_MAPPINGS") {
        registry.extend_directory(&PathBuf::from(path)).unwrap();
    }
    let petclinic = project("ULTRAFAST_PETCLINIC");
    let classpath = Classpath::maven(&petclinic).unwrap();
    assert!(!classpath.entries().is_empty());
    let attributed = Frontend::new(17)
        .analyze_project(&petclinic, classpath.entries())
        .unwrap();
    inventory("PetClinic", &attributed, &registry, 30);

    let realworld = project("ULTRAFAST_REALWORLD");
    let classpath = Classpath::gradle(&realworld, ":").unwrap();
    assert!(!classpath.entries().is_empty());
    let attributed = Frontend::new(25)
        .analyze_project(&realworld, classpath.entries())
        .unwrap();
    inventory("RealWorld", &attributed, &registry, 55);
}
