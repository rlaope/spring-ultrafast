use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use ultrafast_thymeleaf::{Binding, Engine, FieldError, Model, Resources, SpelObject, Value};

fn html_paths(root: &Path) -> Vec<PathBuf> {
    fn visit(directory: &Path, result: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, result);
            } else if path.extension().is_some_and(|ext| ext == "html") {
                result.push(path);
            }
        }
    }
    let mut paths = Vec::new();
    visit(root, &mut paths);
    paths.sort();
    paths
}
struct NamedObject {
    ty: &'static str,
    properties: BTreeMap<&'static str, Value>,
    display: Option<&'static str>,
}
impl SpelObject for NamedObject {
    fn type_name(&self) -> &str {
        self.ty
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        self.properties.get(name).cloned()
    }
    fn to_java_string(&self) -> String {
        self.display.unwrap_or(self.ty).into()
    }
}
fn object(
    ty: &'static str,
    display: Option<&'static str>,
    props: &[(&'static str, Value)],
) -> Value {
    Value::object(Arc::new(NamedObject {
        ty,
        display,
        properties: props.iter().cloned().collect(),
    }))
}
fn visit(fresh: bool) -> Value {
    object(
        "Oracle$Visit",
        None,
        &[
            ("new", Value::Bool(fresh)),
            ("date", Value::str("2024-02-29")),
            ("description", Value::str("Check & care")),
        ],
    )
}
fn model() -> Model {
    let pet = object(
        "Oracle$Pet",
        Some("Milo"),
        &[
            ("id", 9.into()),
            ("name", Value::str("Milo")),
            ("birthDate", Value::str("2020-02-29")),
            ("type", Value::str("cat")),
            ("new", true.into()),
            ("visits", Value::list(vec![visit(false)])),
        ],
    );
    let owner = object(
        "Oracle$Owner",
        None,
        &[
            ("id", 7.into()),
            ("firstName", Value::str("Ada")),
            ("lastName", Value::str("O'Neil")),
            ("address", Value::str("1 <Main> & Co.")),
            ("city", Value::str("Paris")),
            ("telephone", Value::str("1234567890")),
            ("new", true.into()),
            ("pets", Value::list(vec![pet.clone()])),
        ],
    );
    let vet = object(
        "Oracle$Vet",
        None,
        &[
            ("firstName", Value::str("Sam")),
            ("lastName", Value::str("Lee")),
            ("nrOfSpecialties", 1.into()),
            (
                "specialties",
                Value::list(vec![Value::map(vec![(
                    Value::str("name"),
                    Value::str("surgery"),
                )])]),
            ),
        ],
    );
    let types = Value::list(vec![Value::str("dog"), Value::str("cat")]);
    Model::default()
        .context_path("/clinic")
        .with("owner", owner.clone())
        .with("pet", pet)
        .with("visit", visit(true))
        .with("types", types.clone())
        .with("listOwners", Value::list(vec![owner]))
        .with("listVets", Value::list(vec![vet]))
        .with("currentPage", 2.into())
        .with("totalPages", 3.into())
        .with("status", 404.into())
        .with("message", Value::str("<message>"))
        .with("minVisitDate", Value::str("2024-01-01"))
        .with("menu", Value::str("home"))
        .with("name", Value::str("name"))
        .with("label", Value::str("Name"))
        .with("type", Value::str("text"))
        .with("items", types)
}

#[test]
fn every_petclinic_template_matches_java_byte_for_byte() {
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let upstream = std::env::var_os("PETCLINIC_RESOURCES")
        .map_or_else(|| local.join("resources"), PathBuf::from);
    let oracle =
        std::env::var_os("THYMELEAF_JAVA_OUTPUT").map_or_else(|| local.join("java"), PathBuf::from);
    let root = upstream.join("templates");
    let paths = html_paths(&root);
    assert_eq!(paths.len(), 12);
    assert_eq!(
        paths
            .iter()
            .map(|p| p.strip_prefix(&root).unwrap())
            .collect::<Vec<_>>(),
        html_paths(&oracle)
            .iter()
            .map(|p| p.strip_prefix(&oracle).unwrap())
            .collect::<Vec<_>>()
    );
    let mut catalog = BTreeMap::new();
    for path in ["messages.properties", "messages_en.properties"] {
        for line in fs::read_to_string(upstream.join("messages").join(path))
            .unwrap()
            .lines()
        {
            if let Some((key, value)) = line.split_once('=') {
                catalog.insert(key.to_owned(), value.to_owned());
            }
        }
    }
    let lookup =
        Arc::new(move |key: &str, _locale: &str, _args: &[String]| catalog.get(key).cloned());
    let mut resources = Resources::default().packaged("templates/empty.html", "");
    for path in &paths {
        resources = resources.packaged(
            format!("templates/{}", path.strip_prefix(&root).unwrap().display()),
            fs::read_to_string(path).unwrap(),
        );
    }
    let engine = Engine::with_resources(resources);
    engine.preflight().unwrap();
    let mut failed = Vec::new();
    for path in &paths {
        let rel = path.strip_prefix(&root).unwrap();
        let template = rel.with_extension("");
        let name = template.to_str().unwrap();
        let mut model = model().messages(lookup.clone());
        if name == "owners/findOwners" {
            model = model.with_binding(
                "owner",
                Binding {
                    errors: vec![FieldError::field("lastName", "Bad surname & punctuation")],
                },
            );
        }
        let rendered = match name {
            "fragments/inputField" | "fragments/selectField" => {
                let call = if name.ends_with("inputField") {
                    "input('Name','name','text')"
                } else {
                    "select('Type','type',${types})"
                };
                let html = format!(
                    r#"<th:block th:object="${{pet}}"><th:block th:replace="~{{{name} :: {call}}}"></th:block></th:block>"#
                );
                engine.render_html("fragment-wrapper", &html, &model)
            }
            "fragments/layout" => {
                // Supply an empty fragment through the same local variable used by the Java fixture.
                engine.render_html("layout-wrapper", r#"<th:block th:with="template=~{}"><th:block th:replace="~{fragments/layout}"></th:block></th:block>"#, &model)
            }
            _ => engine.render(name, &model),
        };
        let expected = fs::read_to_string(oracle.join(rel)).unwrap();
        match rendered {
            Ok(actual) if actual == expected => {
                println!("{name}: {} bytes identical", actual.len())
            }
            Ok(actual) => {
                let position = expected
                    .bytes()
                    .zip(actual.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(expected.len().min(actual.len()));
                let line = expected.as_bytes()[..position]
                    .iter()
                    .filter(|&&b| b == b'\n')
                    .count();
                if let Some(output) = std::env::var_os("THYMELEAF_DEBUG_OUTPUT") {
                    let dest = PathBuf::from(output).join(rel);
                    fs::create_dir_all(dest.parent().unwrap()).unwrap();
                    fs::write(dest, &actual).unwrap();
                }
                failed.push(format!(
                    "{name}: byte {position}, line {}\n  Java: {:?}\n  Rust: {:?}",
                    line + 1,
                    expected.lines().nth(line),
                    actual.lines().nth(line)
                ));
            }
            Err(error) => failed.push(format!("{name}: {error}")),
        }
    }
    assert!(failed.is_empty(), "{}\n", failed.join("\n"));
}
