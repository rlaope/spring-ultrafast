use std::{env, fmt::Write as _, fs, path::PathBuf, process::Command};

use ultrafast_jdk::regex::syntax::{
    CASE_INSENSITIVE, Dialect, Error, Expr, Repetition, Set, parse,
};

fn units(units: impl IntoIterator<Item = u16>) -> String {
    let mut output = String::new();
    for unit in units {
        write!(&mut output, "{unit:04x}").unwrap();
    }
    output
}

fn java() -> PathBuf {
    env::var_os("JAVA_HOME").map_or_else(
        || PathBuf::from("java"),
        |home| PathBuf::from(home).join("bin/java"),
    )
}

#[test]
fn parser_preserves_capture_numbers_scope_and_literal_units() {
    let pattern = "(?<one>[a-z&&[^m]])(?i:é??)(x)\\k<one>";
    let parsed = parse(
        &pattern.encode_utf16().collect::<Vec<_>>(),
        0,
        Dialect::from_jdk_feature(26),
    )
    .unwrap();
    assert_eq!(parsed.flags, 0);
    assert_eq!(parsed.names.get("one"), Some(&1));
    assert_eq!(parsed.groups, 2);
    let Expr::Seq(nodes) = parsed.root else {
        panic!("expected concatenation");
    };
    assert!(
        matches!(&nodes[0], Expr::Group { capture: Some(1), body, .. }
        if matches!(body.as_ref(), Expr::Char(Set::Intersection(parts), 0) if parts.len() == 2))
    );
    assert!(matches!(&nodes[1], Expr::Group { capture: None, body, .. }
        if matches!(body.as_ref(), Expr::Repeat { min: 0, max: Some(1), order: Repetition::Lazy, body }
            if **body == Expr::Char(Set::One(u32::from('é')), CASE_INSENSITIVE))));
    assert_eq!(
        nodes[3],
        Expr::BackRef {
            capture: 1,
            flags: 0
        }
    );
    let parsed = parse(&[0xd83d, 0xde00, 0xd800], 0, Dialect::from_jdk_feature(26)).unwrap();
    assert_eq!(
        parsed.root,
        Expr::Seq(vec![
            Expr::Char(Set::One(0x1f600), 0),
            Expr::Char(Set::One(0xd800), 0)
        ])
    );
}

#[test]
fn regex_parser_matches_openjdk() {
    let corpus = [
        "",
        "^([\\w_\\-]+\\.)([\\w_\\-]+\\.)([\\w_\\-]+)$",
        "[ -]",
        "\\.",
        "(?:ab|c)+?",
        "a*+",
        "x{0,3}+",
        "(?=a|b)",
        "(?<!^).",
        "(?<=a*)",
        "(?<letter>é)\\k<letter>",
        "(a)(b)\\12",
        "\\2(a)(b)",
        "\\08",
        "(?Ud)",
        "(?uU)(?-u)",
        "(?U)(?-U)",
        "((?i)a)B",
        "(?-i:a)",
        "(?c)",
        "(?x:a # comment\n b)",
        "(?>a?)*",
        "[^a-z&&[^m-p]]",
        "[\\d-a]",
        "[a&&]",
        "[&&a]",
        "\\v\\R\\h",
        "\\x{1f600}\\uD83D\\uDE00",
        "\\cD\\012\\0",
        "\\b{g}\\X",
        "\\p{IsGreek}+",
        "[\\p{ASCII}&&\\P{Cc}]",
        "\\N{LATIN SMALL LETTER A}",
        "á\\Q *[|]\\E?",
        "(",
        ")",
        "[]",
        "[z-a]",
        #[cfg(feature = "jdk-regex-data")]
        "[a-",
        "[",
        "\\",
        "\\j",
        "a{",
        "a{3",
        "a{3,2}",
        "*",
        "a**",
        "(?=a",
        "(?@a)",
        "(?<a>x)(?<a>y)",
        "(?<0>a)",
        "(?<>a)",
        "(?<a_b>x)",
        "\\k<a>",
        "\\k",
        "\\k<3>",
        "\\k<>",
        "\\uZZZZ",
        "\\xZ0",
        "\\x{110000}",
        "\\u12",
        "\\x{z}",
        "\\x{}",
        "\\0",
        "\\c",
        "[\\b]",
        "[a-\\d]",
        "a{1,a}",
        "a{2147483648}",
        "(a)(?<=\\1)",
        "(?l)",
        "😀(",
        "😀]\\j",
        "a\\Q***\\E)",
        "a\\Q***\\E[",
        "(?#comment)",
        "\\p{",
        "\\p{}",
        #[cfg(feature = "jdk-regex-data")]
        "\\p{NoSuch}",
        #[cfg(feature = "jdk-regex-data")]
        "a\\p{sc=NoSuch}",
        #[cfg(feature = "jdk-regex-data")]
        "\\p{blk=NoSuch}",
        #[cfg(feature = "jdk-regex-data")]
        "\\p{gc=NoSuch}",
        #[cfg(feature = "jdk-regex-data")]
        "\\p{foo=Bar}",
        #[cfg(feature = "jdk-regex-data")]
        "\\pX",
        #[cfg(feature = "jdk-regex-data")]
        "\\N{NO SUCH CHAR}",
        #[cfg(feature = "jdk-regex-data")]
        "[\\N{LATIN SMALL LETTER A}-z]",
        "\\b{x}",
        "{}",
        "{1}a",
        "(?-)",
        "(?)",
        "(?i:)",
    ];
    let mut cases: Vec<_> = corpus
        .iter()
        .flat_map(|pattern| {
            [0, 2, 16, 32, 66, 256]
                .into_iter()
                .map(move |flags| (flags, pattern.encode_utf16().collect::<Vec<_>>()))
        })
        .collect();
    cases.extend([
        (0, vec![0xd800]),
        (0, vec![0xdc00, u16::from(b'(')]),
        (0, vec![0xd800, 0xdfff]),
        (0, vec![0, u16::from(b'(')]),
        (512, vec![]),
        (-1, vec![]),
    ]);
    let scratch = tempfile::tempdir().unwrap();
    let input = scratch.path().join("input.tsv");
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/oracle/RegexOracle.java");
    let mut data = String::new();
    for (flags, pattern) in &cases {
        writeln!(&mut data, "{flags}\t{}\t", units(pattern.iter().copied())).unwrap();
    }
    fs::write(&input, data).unwrap();
    let output = Command::new(java())
        .args(["--source", "17"])
        .arg(source)
        .arg("parse")
        .arg(input)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = String::from_utf8(output.stdout).unwrap();
    let mut lines = output.lines();
    let feature: u32 = lines.next().unwrap().parse().unwrap();
    let expected: Vec<_> = lines.collect();
    assert_eq!(expected.len(), cases.len());
    #[cfg(feature = "jdk-regex-data")]
    let dialect = ultrafast_jdk::regex::build_dialect();
    #[cfg(not(feature = "jdk-regex-data"))]
    let dialect = Dialect::from_jdk_feature(feature);
    let mut failures = Vec::new();
    for ((flags, pattern), expected) in cases.iter().zip(expected) {
        let actual = match parse(pattern, *flags, dialect) {
            Ok(parsed) => format!("OK\t{}\t{}", parsed.flags, parsed.groups),
            Err(Error::Syntax { index, description }) => {
                format!("ERROR\t{index}\t{}", units(description.encode_utf16()))
            }
            Err(Error::Flags(message)) => format!("FLAGS\t{}", units(message.encode_utf16())),
            Err(error) => format!("{error:?}"),
        };
        if actual != expected {
            let decode = |line: &str| {
                let fields: Vec<_> = line.split('\t').collect();
                if matches!(fields.first(), Some(&"ERROR" | &"FLAGS")) {
                    let utf16: Vec<_> = fields
                        .last()
                        .unwrap()
                        .as_bytes()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|unit| {
                            u16::from_str_radix(std::str::from_utf8(unit).unwrap(), 16).unwrap()
                        })
                        .collect();
                    format!(
                        "{} {:?}",
                        fields[..fields.len() - 1].join(" "),
                        String::from_utf16_lossy(&utf16)
                    )
                } else {
                    line.to_owned()
                }
            };
            failures.push(format!(
                "pattern {:?} (units {}) flags {flags}:\n  JVM {}\n  Rust {}",
                String::from_utf16_lossy(pattern),
                units(pattern.iter().copied()),
                decode(expected),
                decode(&actual)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} mismatches:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!(
        "OpenJDK {feature}: {} compiled regex syntax cases match",
        cases.len()
    );
}
