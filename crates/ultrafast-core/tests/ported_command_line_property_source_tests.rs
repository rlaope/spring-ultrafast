//! Ported from `org.springframework.core.env.JOptCommandLinePropertySourceTests`.
//!
//! ultrafast has no JOpt Simple integration; its `CommandLinePropertySource` is
//! `SimpleCommandLinePropertySource`, which these tests exercise with the same arguments and
//! the same `CommandLinePropertySource` contract (`--name=value`, `--flag`, repeated options
//! joined with `,`, `nonOptionArgs`).
#![allow(non_snake_case)]

use ultrafast_core::PropertySource;
use ultrafast_core::env::SimpleCommandLinePropertySource;

fn ps(args: &[&str]) -> SimpleCommandLinePropertySource {
    SimpleCommandLinePropertySource::new(args).unwrap()
}

#[test]
fn j_opt_command_line_property_source_tests__with_required_arg_and_arg_is_present() {
    assert_eq!(
        ps(&["--foo=bar"]).get_property("foo").as_deref(),
        Some("bar")
    );
}

#[test]
fn j_opt_command_line_property_source_tests__with_optional_arg_and_arg_is_missing() {
    let ps = ps(&["--foo"]);
    assert!(ps.contains_property("foo"));
    assert_eq!(ps.get_property("foo").as_deref(), Some(""));
}

#[test]
fn j_opt_command_line_property_source_tests__with_optional_arg_and_arg_is_empty() {
    let ps = ps(&["--foo="]);
    assert!(ps.contains_property("foo"));
    assert_eq!(ps.get_property("foo").as_deref(), Some(""));
}

#[test]
fn j_opt_command_line_property_source_tests__with_no_arg() {
    let ps = ps(&["--o1"]);
    assert!(ps.contains_property("o1"));
    assert!(!ps.contains_property("o2"));
    assert_eq!(ps.get_property("o1").as_deref(), Some(""));
    assert_eq!(ps.get_property("o2"), None);
}

#[test]
fn j_opt_command_line_property_source_tests__with_required_arg_and_multiple_args_present_using_repeated_option()
 {
    let ps = ps(&["--foo=bar", "--foo=baz", "--foo=biz"]);
    assert_eq!(
        ps.args().option_values("foo").unwrap(),
        &["bar".to_string(), "baz".to_string(), "biz".to_string()]
    );
    assert_eq!(ps.get_property("foo").as_deref(), Some("bar,baz,biz"));
}

#[test]
fn j_opt_command_line_property_source_tests__with_missing_option() {
    let none: [&str; 0] = [];
    let ps = SimpleCommandLinePropertySource::new(&none).unwrap();
    assert_eq!(ps.get_property("foo"), None);
}

#[test]
fn j_opt_command_line_property_source_tests__with_dotted_option_name() {
    let ps = ps(&["--spring.profiles.active=p1"]);
    assert_eq!(
        ps.get_property("spring.profiles.active").as_deref(),
        Some("p1")
    );
}

#[test]
fn j_opt_command_line_property_source_tests__with_default_non_option_args_name_and_no_non_option_args_present()
 {
    let ps = ps(&["--o1=v1", "--o2"]);
    assert!(!ps.contains_property("nonOptionArgs"));
    assert!(ps.contains_property("o1"));
    assert!(ps.contains_property("o2"));
    assert!(!ps.contains_property("nonOptionArgs"));
    assert_eq!(ps.get_property("nonOptionArgs"), None);
    assert_eq!(ps.property_names().unwrap().len(), 2);
}

#[test]
fn j_opt_command_line_property_source_tests__with_default_non_option_args_name_and_non_option_args_present()
 {
    let ps = ps(&["--o1=v1", "noa1", "--o2", "noa2"]);
    assert!(ps.contains_property("nonOptionArgs"));
    assert!(ps.contains_property("o1"));
    assert!(ps.contains_property("o2"));
    assert_eq!(
        ps.get_property("nonOptionArgs").as_deref(),
        Some("noa1,noa2")
    );
}

#[test]
fn j_opt_command_line_property_source_tests__with_custom_non_option_args_name_and_no_non_option_args_present()
 {
    let mut ps = ps(&["--o1=v1", "noa1", "--o2", "noa2"]);
    ps.set_non_option_args_property_name("NOA");
    assert!(!ps.contains_property("nonOptionArgs"));
    assert!(ps.contains_property("NOA"));
    assert!(ps.contains_property("o1"));
    assert!(ps.contains_property("o2"));
    assert_eq!(ps.get_property("NOA").as_deref(), Some("noa1,noa2"));
}

#[test]
fn j_opt_command_line_property_source_tests__with_required_arg_of_type_enum() {
    assert_eq!(
        ps(&["--o1=VAL_1"]).get_property("o1").as_deref(),
        Some("VAL_1")
    );
}
