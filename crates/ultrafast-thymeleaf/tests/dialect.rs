use ultrafast_thymeleaf::{Engine, Model, Value};

#[test]
fn text_escapes_and_utext_does_not_reprocess_markup() {
    let engine = Engine::new();
    let model = Model::default().with("value", Value::str("<b th:text=\"bad\">&'</b>"));
    let html = engine
        .render_html(
            "inline.html",
            r#"<p th:text="${value}">fallback</p><div th:utext="${value}"></div>"#,
            &model,
        )
        .unwrap();
    assert_eq!(
        html,
        "<p>&lt;b th:text=&quot;bad&quot;&gt;&amp;&#39;&lt;/b&gt;</p><div><b th:text=\"bad\">&'</b></div>"
    );
}

#[test]
fn markup_preflight_rejects_unreached_directives() {
    let err = Engine::new()
        .check_html(
            "templates/example.html",
            "<div th:if=\"false\">\n  <p th:imaginary=\"42\"></p>\n</div>",
        )
        .unwrap_err()
        .to_string();
    assert!(
        err.starts_with("UF0110 unsupported th:imaginary at templates/example.html:2"),
        "{err}"
    );
    assert!(err.contains("issues/new?template=unsupported-api.yml"));
}

#[test]
fn nested_scopes_iteration_status_and_inline_expressions() {
    let model = Model::default().with("items", Value::list(vec![Value::from(3), Value::from(9)]));
    let html = Engine::new().render_html("inline.html", r#"<th:block th:each="n, s : ${items}" th:if="${!s.first}" th:with="a=${n+1}, b=${a+1}">[[${s.count}]]:[[${b}]]</th:block>"#, &model).unwrap();
    assert_eq!(html, "2:11");
}

#[test]
fn errors_override_text_and_retain_rejected_value() {
    use ultrafast_thymeleaf::{Binding, FieldError};
    let model = Model::default()
        .with(
            "bean",
            Value::map(vec![(Value::str("name"), Value::str("valid"))]),
        )
        .with_binding(
            "bean",
            Binding {
                errors: vec![
                    FieldError::field("name", "bad & text").rejected(Value::str("<rejected>")),
                    FieldError::field("name", "short"),
                ],
            },
        );
    let html = Engine::new().render_html("inline.html", r#"<form th:object="${bean}"><input th:field="*{name}"><i th:text="'no'" th:errors="*{name}"></i></form>"#, &model).unwrap();
    assert_eq!(
        html,
        r#"<form><input id="name" name="name" value="&lt;rejected&gt;"><i>bad &amp; text<br />short</i></form>"#
    );
}
