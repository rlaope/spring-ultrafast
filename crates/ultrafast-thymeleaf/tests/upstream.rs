//! Port from Thymeleaf 3.1.7 TemplateEngineTest.
use ultrafast_thymeleaf::{Engine, Model};

#[test]
fn test_string_template() {
    let engine = Engine::new();
    let context = Model::default().locale("en");
    for (template, expected) in [
        ("Hello [[#{something}]]", "Hello ??something_en??"),
        ("Hello [[23+35]]", "Hello 58"),
    ] {
        assert_eq!(
            engine
                .render_html("string template", template, &context)
                .unwrap(),
            expected
        );
    }
}
