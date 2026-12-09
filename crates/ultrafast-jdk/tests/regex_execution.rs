use std::{env, fmt::Write as _, fs, path::PathBuf, process::Command};
#[cfg(not(feature = "jdk-regex-data"))]
use ultrafast_jdk::regex::syntax::Dialect;
use ultrafast_jdk::regex::{
    matcher::{Capture, Engine, MatchResult},
    syntax::parse,
};

fn units(input: &[u16]) -> String {
    let mut output = String::new();
    for unit in input {
        write!(&mut output, "{unit:04x}").unwrap();
    }
    output
}

fn rust_capture(out: &mut String, m: MatchResult, input: &[u16]) {
    for cap in m.captures {
        if let Some(Capture { start, end }) = cap {
            write!(out, ":{start},{end},{}", units(&input[start..end])).unwrap();
        } else {
            out.push_str(":-1,-1,-");
        }
    }
}

#[cfg(not(feature = "jdk-regex-data"))]
#[test]
fn unsupported_regex_semantics_are_not_approximated_by_the_interpreter() {
    use ultrafast_jdk::regex::matcher::RunError;
    let dialect = Dialect::from_jdk_feature(17);
    for (flags, pattern, why) in [
        (128, "é", "canonical equivalence"),
        (256, "\\w", "Unicode character classes"),
        (66, "é", "Unicode case folding"),
        (0, "\\p{IsGreek}", "Unicode property/name lookup"),
        (
            0,
            "\\N{LATIN SMALL LETTER A}",
            "Unicode property/name lookup",
        ),
        (0, "\\X", "grapheme boundaries"),
    ] {
        let parsed = parse(&pattern.encode_utf16().collect::<Vec<_>>(), flags, dialect).unwrap();
        assert!(
            matches!(Engine::new(&parsed, dialect), Err(RunError::Unsupported(reason)) if reason == why)
        );
    }
    let parsed = parse(&"\\bé\\b".encode_utf16().collect::<Vec<_>>(), 0, dialect).unwrap();
    assert_eq!(
        Engine::new(&parsed, dialect).unwrap().matches(&[233]),
        Err(RunError::Unsupported(
            "OpenJDK 17 non-ASCII word boundaries"
        ))
    );
}

#[test]
fn utf16_matcher_matches_openjdk() {
    let patterns = [
        (0, ""),
        (0, "."),
        (32, "."),
        (1, "."),
        (0, "^"),
        (0, "$"),
        (8, "^|$"),
        (0, "\\A|\\z"),
        (0, "\\Z"),
        (0, "(?<!^)."),
        (0, "(?<=a)."),
        (0, "(?<!a)."),
        (0, "(?=a.)a"),
        (0, "(?=a(?<x>.))a"),
        (0, "(?!a)."),
        (0, "\\G.?"),
        (0, "a*"),
        (0, "a*?"),
        (0, "a*+a"),
        (0, "a+a"),
        (0, "a+?a"),
        (0, "a{0,3}a"),
        (0, "a{0,3}+a"),
        (0, "(ab|a)b"),
        (0, "(?>ab|a)b"),
        (0, "(?:a|ab)c"),
        (0, "(a(b)?)+"),
        (0, "(a)?b\\1"),
        (0, "(?<x>a|b)\\k<x>"),
        (0, "(a*)\\1"),
        (0, "[ab]+"),
        (0, "[^a-z&&[^m-p]]"),
        (0, "[a-z&&[^m-p]]"),
        (2, "[A-Z]+"),
        (0, "\\d+"),
        (0, "\\s+"),
        (0, "\\h+"),
        (0, "\\v+"),
        (0, "\\R"),
        (0, "\\w+"),
        (0, "\\."),
        (0, "[ -]"),
        (0, "(ab)?(?:a|b)+?"),
        (0, "\\Q.*\\E"),
        (16, "[a]?"),
        (0, "^([\\w_\\-]+\\.)([\\w_\\-]+\\.)([\\w_\\-]+)$"),
        #[cfg(feature = "jdk-regex-data")]
        (256, "\\w+|\\d+|\\s+"),
        #[cfg(feature = "jdk-regex-data")]
        (66, "(?<c>[a-z])\\k<c>|é|Σ|𐐀"),
        #[cfg(feature = "jdk-regex-data")]
        (66, "[İſKµẞ]"),
        #[cfg(feature = "jdk-regex-data")]
        (66, "ß"),
        #[cfg(feature = "jdk-regex-data")]
        (66, "[İ-İ]"),
        #[cfg(feature = "jdk-regex-data")]
        (66, "[I-I]"),
        #[cfg(feature = "jdk-regex-data")]
        (
            0,
            "\\p{IsAlpha}|\\p{IsWhiteSpace}|\\p{IsHexDigit}|\\p{IsNoncharacterCodePoint}",
        ),
        #[cfg(feature = "jdk-regex-data")]
        (
            0,
            "[\\p{IsGreek}&&\\p{L}]|\\p{sc=Deseret}|\\p{InCombiningDiacriticalMarks}",
        ),
        #[cfg(feature = "jdk-regex-data")]
        (66, "\\p{javaLowerCase}|\\p{Lu}|\\p{IsUppercase}"),
        #[cfg(feature = "jdk-regex-data")]
        (256, "\\p{Lower}|\\p{IsJoin_Control}|\\p{gc=Nd}"),
        #[cfg(feature = "jdk-regex-data")]
        (0, "\\N{LATIN SMALL LETTER A}|\\N{GRINNING FACE}"),
        #[cfg(feature = "jdk-regex-data")]
        (0, "\\b"),
        #[cfg(feature = "jdk-regex-data")]
        (0, "\\B"),
        #[cfg(feature = "jdk-regex-data")]
        (256, "\\b"),
        #[cfg(feature = "jdk-regex-data")]
        (256, "\\B"),
        #[cfg(feature = "jdk-regex-data")]
        (0, "\\X"),
        #[cfg(feature = "jdk-regex-data")]
        (0, "\\b{g}"),
        #[cfg(feature = "jdk-regex-data")]
        (0, "(?<!^)\\X"),
        #[cfg(feature = "jdk-regex-data")]
        (0, ".\\b{g}"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "é+|Å|가|Ǻ|ạ́"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "é+|Å|가"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "[é-ê]|[Å]|[a-z]|[é]"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "[^é]"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "\\p{L}́"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "\\P{L}"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "\\u00e9|\\Qé\\E"),
        #[cfg(feature = "jdk-regex-data")]
        (0, "(?c)[é]|(?c)é"),
        #[cfg(feature = "jdk-regex-data")]
        (128, "(?-c)[é]|(?-c)é"),
        #[cfg(feature = "jdk-regex-data")]
        (144, "é"),
    ];
    let mut inputs: Vec<Vec<_>> = [
        "",
        "a",
        "aa",
        "ab",
        "abc",
        "aab",
        "aba",
        "bb",
        "ZZ",
        "mno",
        "a.b.c",
        "0-._.z",
        "1 a",
        "\r\n",
        "\na\n",
        "é",
        "e\u{301}",
        "!\u{301}",
        "_\u{301}",
        "𐐀𐐨",
        "𐐀\u{301}",
        "λΣςσ",
        "İıiIſKsK",
        "µΜμẞß",
        "ẞ",
        "ß",
        "i",
        "İ",
        "ı",
        "I",
        "\u{ff1a}\u{fdd0}",
        "\u{200c}١\u{2003}",
        "e\u{301}\u{301}",
        "éé",
        "e\u{301}e\u{301}",
        "e\u{302}",
        "a\u{301}",
        "a\u{323}\u{301}",
        "a\u{301}\u{323}",
        "ạ\u{301}",
        "á\u{323}",
        "Å",
        "Å",
        "A\u{30a}",
        "A\u{30a}\u{301}",
        "Ǻ",
        "가",
        "가",
        "\u{600}A\u{300}",
        "🇰🇷🇺🇸🇦",
        "👩🏽‍💻",
        "क्‍क",
        "क्क",
        "\r\ne\u{301}",
        "a😀b",
        "😀",
        "a\u{2028}b",
        "é\u{2003}a",
    ]
    .iter()
    .map(|s| s.encode_utf16().collect())
    .collect();
    inputs.extend([vec![0xd800], vec![0xdc00, 97], vec![0, 0xd800, 10]]);
    let scratch = tempfile::tempdir().unwrap();
    let fixture = scratch.path().join("input.tsv");
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/oracle/RegexOracle.java");
    let java = env::var_os("JAVA_HOME").map_or_else(
        || PathBuf::from("java"),
        |home| PathBuf::from(home).join("bin/java"),
    );
    let mut data = String::new();
    let cases = patterns
        .iter()
        .flat_map(|(f, p)| inputs.iter().map(move |i| (*f, *p, i)))
        .collect::<Vec<_>>();
    for (flags, p, input) in &cases {
        writeln!(
            data,
            "{flags}\t{}\t{}",
            units(&p.encode_utf16().collect::<Vec<_>>()),
            units(input)
        )
        .unwrap();
    }
    fs::write(&fixture, data).unwrap();
    let output = Command::new(java)
        .args(["--source", "17"])
        .arg(source)
        .arg("match")
        .arg(fixture)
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
    #[cfg(feature = "jdk-regex-data")]
    let dialect = ultrafast_jdk::regex::build_dialect();
    #[cfg(not(feature = "jdk-regex-data"))]
    let dialect = Dialect::from_jdk_feature(feature);
    let expected: Vec<_> = lines.collect();
    assert_eq!(expected.len(), cases.len());
    let mut errors = Vec::new();
    for ((flags, p, input), exp) in cases.iter().zip(expected) {
        let pattern = parse(&p.encode_utf16().collect::<Vec<_>>(), *flags, dialect).unwrap();
        let engine = Engine::new(&pattern, dialect).unwrap();
        let mut act = format!("OK\t{}\t{}\t", pattern.flags, pattern.groups);
        if let Some(m) = engine.matches(input).unwrap() {
            rust_capture(&mut act, m, input);
        }
        act.push('\t');
        for m in engine.find(input).unwrap() {
            rust_capture(&mut act, m, input);
            act.push(';');
        }
        for limit in [0, -1, 2] {
            act.push('\t');
            for part in engine.split(input, limit).unwrap() {
                act.push_str(&units(part));
                act.push(';');
            }
        }
        if act != exp {
            errors.push(format!(
                "{flags} {p:?} {:?} ({})\n JVM {exp:?}\n RST {act:?}",
                String::from_utf16_lossy(input),
                units(input)
            ));
        }
    }
    assert!(
        errors.is_empty(),
        "{} of {} mismatches:\n{}",
        errors.len(),
        cases.len(),
        errors[..errors.len().min(32)].join("\n")
    );
    println!(
        "OpenJDK {feature}: {} regex pattern/input pairs match (ranges, captures, split)",
        cases.len()
    );
}
