//! Ports of the four parameterized upstream StandardLinkBuilderTest methods.
use crate::{Value, render::build_link};

#[test]
fn javascript_scheme_refused() {
    for base in [
        "javascript:void(0)",
        "JavaScript:void(0)",
        "\u{1}javascript:void(0)",
        "\0 \u{1f}javascript:void(0)",
        "java\tscript:void(0)",
        "java\nscript:void(0)",
        "javascript\r:void(0)",
        "\tj\na\rv\ta\ns\rc\tr\ni\rp\tt\n:void(0)",
    ] {
        let err = build_link(base.into(), vec![], "").unwrap_err();
        assert!(
            err.contains("'javascript:' is forbidden in this context"),
            "{base:?}: {err}"
        );
    }
}

#[test]
fn other_links_allowed() {
    for base in [
        "javascript",
        "javascript.html",
        "javascripts/app.js",
        "java\tscripts/app.js",
        "java script:void(0)",
        "\u{c}java\u{c}script:void(0)",
        "page?x=javascript:void(0)",
        "http://example.com/javascript:void(0)",
    ] {
        assert_eq!(build_link(base.into(), vec![], "").unwrap(), base);
    }
}

#[test]
fn javascript_scheme_refused_with_variable_templates() {
    for (base, value) in [
        ("{p}", "javascript:void(0)"),
        ("{/p}", "javascript:void(0)"),
        ("{p}:void(0)", "javascript"),
        ("java{p}:void(0)", "script"),
        ("{p}#x", "javascript:void(0)"),
    ] {
        let err = build_link(base.into(), vec![("p", Some(Value::str(value)))], "").unwrap_err();
        assert!(
            err.contains("'javascript:' is forbidden in this context"),
            "{base:?}: {err}"
        );
    }
}

#[test]
fn other_links_with_variable_templates_allowed() {
    for (base, value, expected) in [
        ("~/{p}", "javascript:void(0)", "/javascript:void(0)"),
        ("x/{p}", "javascript:void(0)", "x/javascript:void(0)"),
        ("{p}/app.js", "javascripts", "javascripts/app.js"),
        ("{p}", "java script:void(0)", "java%20script:void(0)"),
        ("{p}", "java\tscript:void(0)", "java%09script:void(0)"),
        (
            "page?x={p}",
            "javascript:void(0)",
            "page?x=javascript:void(0)",
        ),
    ] {
        assert_eq!(
            build_link(base.into(), vec![("p", Some(Value::str(value)))], "").unwrap(),
            expected
        );
    }
}
