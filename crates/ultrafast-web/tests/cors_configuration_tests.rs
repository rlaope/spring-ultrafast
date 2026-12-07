//! Port of Spring's `CorsConfigurationTests`.
#![allow(non_snake_case)]

use ultrafast_web::{CorsConfiguration, HttpMethod};

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn cors_configuration_tests__set_null_values() {
    let mut c = CorsConfiguration::new();
    c.set_allowed_origins(None);
    assert!(c.get_allowed_origins().is_none());
    c.set_allowed_origin_patterns(None);
    assert!(c.get_allowed_origin_patterns().is_none());
    c.set_allowed_headers(None);
    assert!(c.get_allowed_headers().is_none());
    c.set_allowed_methods(None);
    assert!(c.get_allowed_methods().is_none());
    c.set_exposed_headers(None);
    assert!(c.get_exposed_headers().is_none());
    c.set_allow_credentials(None);
    assert!(c.get_allow_credentials().is_none());
    c.set_allow_private_network(None);
    assert!(c.get_allow_private_network().is_none());
    c.set_max_age(None);
    assert!(c.get_max_age().is_none());
}

#[test]
fn cors_configuration_tests__set_values() {
    let mut c = CorsConfiguration::new();
    c.add_allowed_origin("*");
    c.add_allowed_origin_pattern("http://*.example.com");
    c.add_allowed_header("*");
    c.add_allowed_method("*");
    c.add_exposed_header("*");
    c.set_allow_credentials(Some(true));
    c.set_allow_private_network(Some(true));
    c.set_max_age(Some(123));
    assert_eq!(c.get_allowed_origins().unwrap(), s(&["*"]));
    assert_eq!(
        c.get_allowed_origin_patterns().unwrap(),
        s(&["http://*.example.com"])
    );
    assert_eq!(c.get_allowed_headers().unwrap(), s(&["*"]));
    assert_eq!(c.get_allowed_methods().unwrap(), s(&["*"]));
    assert_eq!(c.get_exposed_headers().unwrap(), s(&["*"]));
    assert_eq!(c.get_allow_credentials(), Some(true));
    assert_eq!(c.get_allow_private_network(), Some(true));
    assert_eq!(c.get_max_age(), Some(123));
}

#[test]
fn cors_configuration_tests__combine_with_null() {
    let mut c = CorsConfiguration::new();
    c.set_allowed_origins(Some(vec!["*"]));
    let c = c.combine(None);
    assert_eq!(c.get_allowed_origins().unwrap(), s(&["*"]));
    assert!(c.get_allowed_origin_patterns().is_none());
}

#[test]
fn cors_configuration_tests__combine_with_null_properties() {
    let mut c = CorsConfiguration::new();
    c.add_allowed_origin("*");
    c.set_allowed_origin_patterns(Some(vec!["http://*.example.com"]));
    c.add_allowed_header("header1");
    c.add_exposed_header("header3");
    c.add_allowed_method("GET");
    c.set_max_age(Some(123));
    c.set_allow_credentials(Some(true));
    c.set_allow_private_network(Some(true));
    let c = c.combine(Some(&CorsConfiguration::new()));
    assert_eq!(c.get_allowed_origins().unwrap(), s(&["*"]));
    assert_eq!(
        c.get_allowed_origin_patterns().unwrap(),
        s(&["http://*.example.com"])
    );
    assert_eq!(c.get_allowed_headers().unwrap(), s(&["header1"]));
    assert_eq!(c.get_exposed_headers().unwrap(), s(&["header3"]));
    assert_eq!(c.get_allowed_methods().unwrap(), s(&["GET"]));
    assert_eq!(c.get_max_age(), Some(123));
    assert_eq!(c.get_allow_credentials(), Some(true));
    assert_eq!(c.get_allow_private_network(), Some(true));
}

#[test]
fn cors_configuration_tests__combine_with_default_permit_values() {
    let config = CorsConfiguration::new().apply_permit_default_values();
    let mut other = CorsConfiguration::new();
    other.add_allowed_origin("https://domain.com");
    other.add_allowed_header("header1");
    other.add_allowed_method("PUT");
    for combined in [config.combine(Some(&other)), other.combine(Some(&config))] {
        assert_eq!(
            combined.get_allowed_origins().unwrap(),
            s(&["https://domain.com"])
        );
        assert_eq!(combined.get_allowed_headers().unwrap(), s(&["header1"]));
        assert_eq!(combined.get_allowed_methods().unwrap(), s(&["PUT"]));
        assert!(combined.get_exposed_headers().unwrap().is_empty());
    }
    for combined in [
        config.combine(Some(&CorsConfiguration::new())),
        CorsConfiguration::new().combine(Some(&config)),
    ] {
        assert_eq!(config.get_allowed_origins().unwrap(), s(&["*"]));
        assert_eq!(config.get_allowed_headers().unwrap(), s(&["*"]));
        assert_eq!(
            combined.get_allowed_methods().unwrap(),
            s(&["GET", "HEAD", "POST"])
        );
        assert!(combined.get_exposed_headers().unwrap().is_empty());
    }
}

#[test]
fn cors_configuration_tests__combine_pattern_with_default_permit_values() {
    let config = CorsConfiguration::new().apply_permit_default_values();
    let mut other = CorsConfiguration::new();
    other.add_allowed_origin_pattern("http://*.com");
    for combined in [other.combine(Some(&config)), config.combine(Some(&other))] {
        assert!(combined.get_allowed_origins().is_none());
        assert_eq!(
            combined.get_allowed_origin_patterns().unwrap(),
            s(&["http://*.com"])
        );
    }
}

#[test]
fn cors_configuration_tests__combine_pattern_with_default_permit_values_and_custom_origin() {
    let mut config = CorsConfiguration::new().apply_permit_default_values();
    config.set_allowed_origins(Some(vec!["https://domain.com"]));
    let mut other = CorsConfiguration::new();
    other.add_allowed_origin_pattern("http://*.com");
    for combined in [other.combine(Some(&config)), config.combine(Some(&other))] {
        assert_eq!(
            combined.get_allowed_origins().unwrap(),
            s(&["https://domain.com"])
        );
        assert_eq!(
            combined.get_allowed_origin_patterns().unwrap(),
            s(&["http://*.com"])
        );
    }
}

#[test]
fn cors_configuration_tests__combine_with_asterisk_wild_card() {
    let mut config = CorsConfiguration::new();
    config.add_allowed_origin("*");
    config.add_allowed_header("*");
    config.add_exposed_header("*");
    config.add_allowed_method("*");
    config.add_allowed_origin_pattern("*");
    let mut other = CorsConfiguration::new();
    other.add_allowed_origin("https://domain.com");
    other.add_allowed_origin_pattern("http://*.company.com");
    other.add_allowed_header("header1");
    other.add_exposed_header("header2");
    other.add_allowed_header("anotherHeader1");
    other.add_exposed_header("anotherHeader2");
    other.add_allowed_method("PUT");
    for c in [config.combine(Some(&other)), other.combine(Some(&config))] {
        assert_eq!(c.get_allowed_origins().unwrap(), s(&["*"]));
        assert_eq!(c.get_allowed_origin_patterns().unwrap(), s(&["*"]));
        assert_eq!(c.get_allowed_headers().unwrap(), s(&["*"]));
        assert_eq!(c.get_exposed_headers().unwrap(), s(&["*"]));
        assert_eq!(c.get_allowed_methods().unwrap(), s(&["*"]));
    }
}

#[test]
fn cors_configuration_tests__combine_with_duplicated_elements() {
    let mut config = CorsConfiguration::new();
    config.add_allowed_origin("https://domain1.com");
    config.add_allowed_origin("https://domain2.com");
    config.add_allowed_header("header1");
    config.add_allowed_header("header2");
    config.add_exposed_header("header3");
    config.add_exposed_header("header4");
    config.add_allowed_method("GET");
    config.add_allowed_method("PUT");
    config.add_allowed_origin_pattern("http://*.domain1.com");
    config.add_allowed_origin_pattern("http://*.domain2.com");
    let mut other = CorsConfiguration::new();
    other.add_allowed_origin("https://domain1.com");
    other.add_allowed_origin_pattern("http://*.domain1.com");
    other.add_allowed_header("header1");
    other.add_exposed_header("header3");
    other.add_allowed_method("GET");
    let c = config.combine(Some(&other));
    assert_eq!(
        c.get_allowed_origins().unwrap(),
        s(&["https://domain1.com", "https://domain2.com"])
    );
    assert_eq!(c.get_allowed_headers().unwrap(), s(&["header1", "header2"]));
    assert_eq!(c.get_exposed_headers().unwrap(), s(&["header3", "header4"]));
    assert_eq!(c.get_allowed_methods().unwrap(), s(&["GET", "PUT"]));
    assert_eq!(
        c.get_allowed_origin_patterns().unwrap(),
        s(&["http://*.domain1.com", "http://*.domain2.com"])
    );
}

#[test]
fn cors_configuration_tests__combine() {
    let mut config = CorsConfiguration::new();
    config.add_allowed_origin("https://domain1.com");
    config.add_allowed_origin_pattern("http://*.domain1.com");
    config.add_allowed_header("header1");
    config.add_exposed_header("header3");
    config.add_allowed_method("GET");
    config.set_max_age(Some(123));
    config.set_allow_credentials(Some(true));
    config.set_allow_private_network(Some(true));
    let mut other = CorsConfiguration::new();
    other.add_allowed_origin("https://domain2.com");
    other.add_allowed_origin_pattern("http://*.domain2.com");
    other.add_allowed_header("header2");
    other.add_exposed_header("header4");
    other.add_allowed_method("PUT");
    other.set_max_age(Some(456));
    other.set_allow_credentials(Some(false));
    other.set_allow_private_network(Some(false));
    let c = config.combine(Some(&other));
    assert_eq!(
        c.get_allowed_origins().unwrap(),
        s(&["https://domain1.com", "https://domain2.com"])
    );
    assert_eq!(c.get_allowed_headers().unwrap(), s(&["header1", "header2"]));
    assert_eq!(c.get_exposed_headers().unwrap(), s(&["header3", "header4"]));
    assert_eq!(c.get_allowed_methods().unwrap(), s(&["GET", "PUT"]));
    assert_eq!(c.get_max_age(), Some(456));
    assert_eq!(c.get_allow_credentials(), Some(false));
    assert_eq!(c.get_allow_private_network(), Some(false));
    assert_eq!(
        c.get_allowed_origin_patterns().unwrap(),
        s(&["http://*.domain1.com", "http://*.domain2.com"])
    );
}

fn origin(c: &CorsConfiguration, o: &str) -> Option<String> {
    c.check_origin(Some(o)).unwrap()
}

#[test]
fn cors_configuration_tests__check_origin_allowed() {
    let mut c = CorsConfiguration::new();
    c.add_allowed_origin("*");
    assert_eq!(origin(&c, "https://domain.com").as_deref(), Some("*"));
    c.set_allow_credentials(Some(true));
    assert!(c.check_origin(Some("https://domain.com")).is_err());
    c.set_allowed_origins(Some(vec!["https://a1.com,https://a2.com"]));
    assert_eq!(
        origin(&c, "https://a1.com").as_deref(),
        Some("https://a1.com")
    );
    assert_eq!(
        origin(&c, "https://a2.com/").as_deref(),
        Some("https://a2.com/")
    );
    c.set_allowed_origins(Some(vec!["https://a1.com, https://a2.com"]));
    assert_eq!(
        origin(&c, "https://a1.com").as_deref(),
        Some("https://a1.com")
    );
    assert_eq!(
        origin(&c, "https://a2.com/").as_deref(),
        Some("https://a2.com/")
    );
    c.set_allowed_origins(Some(vec!["https://domain.com"]));
    assert_eq!(
        origin(&c, "https://domain.com").as_deref(),
        Some("https://domain.com")
    );
    assert_eq!(
        origin(&c, "https://domain.com/").as_deref(),
        Some("https://domain.com/")
    );
    c.set_allowed_origins(Some(vec!["https://domain.com/"]));
    assert_eq!(
        origin(&c, "https://domain.com").as_deref(),
        Some("https://domain.com")
    );
    assert_eq!(
        origin(&c, "https://domain.com/").as_deref(),
        Some("https://domain.com/")
    );
    c.set_allow_credentials(Some(false));
    assert_eq!(
        origin(&c, "https://domain.com").as_deref(),
        Some("https://domain.com")
    );
}

#[test]
fn cors_configuration_tests__check_origin_not_allowed() {
    let mut c = CorsConfiguration::new();
    assert_eq!(c.check_origin(None).unwrap(), None);
    assert_eq!(origin(&c, "https://domain.com"), None);
    c.add_allowed_origin("*");
    assert_eq!(c.check_origin(None).unwrap(), None);
    c.set_allowed_origins(Some(vec!["https://domain1.com"]));
    assert_eq!(origin(&c, "https://domain2.com"), None);
    c.set_allowed_origins(Some(vec![]));
    assert_eq!(origin(&c, "https://domain.com"), None);
}

#[test]
fn cors_configuration_tests__check_origin_pattern_allowed() {
    let c = CorsConfiguration::new();
    assert_eq!(origin(&c, "https://domain.com"), None);
    let mut c = c.apply_permit_default_values();
    assert_eq!(origin(&c, "https://domain.com").as_deref(), Some("*"));
    c.set_allow_credentials(Some(true));
    assert!(c.check_origin(Some("https://domain.com")).is_err());
    c.add_allowed_origin_pattern("https://*.domain.com");
    assert_eq!(
        origin(&c, "https://example.domain.com").as_deref(),
        Some("https://example.domain.com")
    );
    c.add_allowed_origin_pattern("https://*.port.domain.com:[*]");
    assert_eq!(
        origin(&c, "https://example.port.domain.com").as_deref(),
        Some("https://example.port.domain.com")
    );
    assert_eq!(
        origin(&c, "https://example.port.domain.com:1234").as_deref(),
        Some("https://example.port.domain.com:1234")
    );
    c.add_allowed_origin_pattern("https://*.specific.port.com:[8080,8081]");
    assert_eq!(
        origin(&c, "https://example.specific.port.com:8080").as_deref(),
        Some("https://example.specific.port.com:8080")
    );
    assert_eq!(
        origin(&c, "https://example.specific.port.com:8081").as_deref(),
        Some("https://example.specific.port.com:8081")
    );
    assert_eq!(origin(&c, "https://example.specific.port.com:1234"), None);
    c.add_allowed_origin_pattern("https://*.a1.com:[8080,8081],https://*.a2.com");
    assert_eq!(
        origin(&c, "https://example.a1.com:8080").as_deref(),
        Some("https://example.a1.com:8080")
    );
    assert_eq!(
        origin(&c, "https://example.a1.com:8081").as_deref(),
        Some("https://example.a1.com:8081")
    );
    assert_eq!(origin(&c, "https://example.a1.com:8082"), None);
    assert_eq!(
        origin(&c, "https://example.a2.com").as_deref(),
        Some("https://example.a2.com")
    );
    c.set_allow_credentials(Some(false));
    assert_eq!(
        origin(&c, "https://example.domain.com").as_deref(),
        Some("https://example.domain.com")
    );
}

#[test]
fn cors_configuration_tests__check_origin_pattern_not_allowed() {
    let mut c = CorsConfiguration::new();
    assert_eq!(c.check_origin(None).unwrap(), None);
    assert_eq!(origin(&c, "https://domain.com"), None);
    c.add_allowed_origin_pattern("*");
    assert_eq!(c.check_origin(None).unwrap(), None);
    c.set_allowed_origin_patterns(Some(vec!["http://*.domain1.com"]));
    assert_eq!(origin(&c, "https://domain2.com"), None);
    c.set_allowed_origin_patterns(Some(vec![]));
    assert_eq!(origin(&c, "https://domain.com"), None);
    c.set_allowed_origin_patterns(Some(vec!["https://*.specific.port.com:[8080,8081]"]));
    assert_eq!(origin(&c, "https://example.specific.port.com:1234"), None);
}

#[test]
fn cors_configuration_tests__check_method_allowed() {
    let mut c = CorsConfiguration::new();
    assert_eq!(
        c.check_http_method(Some(&HttpMethod::GET)).unwrap(),
        vec![HttpMethod::GET, HttpMethod::HEAD]
    );
    c.add_allowed_method("GET");
    assert_eq!(
        c.check_http_method(Some(&HttpMethod::GET)).unwrap(),
        vec![HttpMethod::GET]
    );
    c.add_allowed_method("POST");
    assert_eq!(
        c.check_http_method(Some(&HttpMethod::GET)).unwrap(),
        vec![HttpMethod::GET, HttpMethod::POST]
    );
    assert_eq!(
        c.check_http_method(Some(&HttpMethod::POST)).unwrap(),
        vec![HttpMethod::GET, HttpMethod::POST]
    );
}

#[test]
fn cors_configuration_tests__check_method_not_allowed() {
    let mut c = CorsConfiguration::new();
    assert!(c.check_http_method(None).is_none());
    assert!(c.check_http_method(Some(&HttpMethod::DELETE)).is_none());
    c.set_allowed_methods(Some(vec![]));
    assert!(c.check_http_method(Some(&HttpMethod::POST)).is_none());
}

#[test]
fn cors_configuration_tests__check_headers_allowed() {
    let mut c = CorsConfiguration::new();
    assert_eq!(c.check_headers(Some(&[])).unwrap(), Vec::<String>::new());
    c.add_allowed_header("header1");
    c.add_allowed_header("header2");
    assert_eq!(
        c.check_headers(Some(&["header1"])).unwrap(),
        s(&["header1"])
    );
    assert_eq!(
        c.check_headers(Some(&["header1", "header2"])).unwrap(),
        s(&["header1", "header2"])
    );
    assert_eq!(
        c.check_headers(Some(&["header1", "header2", "header3"]))
            .unwrap(),
        s(&["header1", "header2"])
    );
}

#[test]
fn cors_configuration_tests__check_headers_not_allowed() {
    let mut c = CorsConfiguration::new();
    assert!(c.check_headers(None).is_none());
    assert!(c.check_headers(Some(&["header1"])).is_none());
    c.set_allowed_headers(Some(vec![]));
    assert!(c.check_headers(Some(&["header1"])).is_none());
    c.add_allowed_header("header2");
    c.add_allowed_header("header3");
    assert!(c.check_headers(Some(&["header1"])).is_none());
}

#[test]
fn cors_configuration_tests__change_permit_default_values() {
    let mut c = CorsConfiguration::new().apply_permit_default_values();
    c.add_allowed_origin("https://domain.com");
    c.add_allowed_header("header1");
    c.add_allowed_method("PATCH");
    assert_eq!(
        c.get_allowed_origins().unwrap(),
        s(&["*", "https://domain.com"])
    );
    assert_eq!(c.get_allowed_headers().unwrap(), s(&["*", "header1"]));
    assert_eq!(
        c.get_allowed_methods().unwrap(),
        s(&["GET", "HEAD", "POST", "PATCH"])
    );
}

#[test]
fn cors_configuration_tests__permit_default_doesnt_set_origin_when_pattern_present() {
    let mut c = CorsConfiguration::new();
    c.add_allowed_origin_pattern("http://*.com");
    let c = c.apply_permit_default_values();
    assert!(c.get_allowed_origins().is_none());
    assert_eq!(
        c.get_allowed_origin_patterns().unwrap(),
        s(&["http://*.com"])
    );
}
