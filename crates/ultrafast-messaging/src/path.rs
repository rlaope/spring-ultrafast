//! Ant-style path matching. Spring: `org.springframework.util.AntPathMatcher` (the destination
//! matcher of the simple broker and of `@MessageMapping`).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use regex::Regex;

/// Spring: `org.springframework.util.PathMatcher`.
pub trait PathMatcher: Send + Sync {
    /// Spring: `isPattern`.
    fn is_pattern(&self, path: &str) -> bool;
    /// Spring: `match`.
    fn matches(&self, pattern: &str, path: &str) -> bool;
    /// Spring: `combine`.
    fn combine(&self, pattern1: &str, pattern2: &str) -> String;
    /// Spring: `extractUriTemplateVariables`.
    fn extract_uri_template_variables(&self, pattern: &str, path: &str) -> HashMap<String, String>;
    /// Spring: `getPatternComparator(path)`.
    fn compare_patterns(&self, path: &str, p1: &str, p2: &str) -> Ordering;
}

struct StringMatcher {
    raw: String,
    exact: bool,
    regex: Option<Regex>,
    variable_names: Vec<String>,
}

impl StringMatcher {
    fn new(pattern: &str, separator: &str, case_sensitive: bool) -> Self {
        let sep = regex::escape(separator);
        let glob = Regex::new(&format!(
            r"\?|\*|\{{((?:\{{[^{sep}]+?\}}|[^{sep}{{}}]|\\[{{}}])+?)\}}"
        ))
        .unwrap_or_else(|_| Regex::new(r"\?|\*").expect("static regex"));
        let mut out = String::new();
        let mut names = Vec::new();
        let mut end = 0;
        let mut any = false;
        for m in glob.captures_iter(pattern) {
            let whole = m.get(0).expect("group 0");
            any = true;
            out.push_str(&regex::escape(&pattern[end..whole.start()]));
            let t = whole.as_str();
            if t == "?" {
                out.push('.');
            } else if t == "*" {
                out.push_str(".*");
            } else if t.starts_with('{') && t.ends_with('}') {
                match t.find(':') {
                    None => {
                        out.push_str("((?s).*)");
                        names.push(m.get(1).map(|g| g.as_str().to_string()).unwrap_or_default());
                    }
                    Some(c) => {
                        out.push('(');
                        out.push_str(&t[c + 1..t.len() - 1]);
                        out.push(')');
                        names.push(t[1..c].to_string());
                    }
                }
            }
            end = whole.end();
        }
        if !any {
            return StringMatcher {
                raw: pattern.to_string(),
                exact: true,
                regex: None,
                variable_names: names,
            };
        }
        out.push_str(&regex::escape(&pattern[end..]));
        let flags = if case_sensitive { "(?s)" } else { "(?si)" };
        let regex = Regex::new(&format!("^{flags}(?:{out})$")).ok();
        StringMatcher {
            raw: pattern.to_string(),
            exact: false,
            regex,
            variable_names: names,
        }
    }

    fn matches(
        &self,
        s: &str,
        case_sensitive: bool,
        vars: Option<&mut HashMap<String, String>>,
    ) -> bool {
        if self.exact {
            return if case_sensitive {
                self.raw == s
            } else {
                self.raw.eq_ignore_ascii_case(s)
            };
        }
        let Some(re) = &self.regex else { return false };
        let Some(caps) = re.captures(s) else {
            return false;
        };
        if let Some(vars) = vars {
            for (i, name) in self.variable_names.iter().enumerate() {
                if let Some(v) = caps.get(i + 1) {
                    vars.insert(name.clone(), v.as_str().to_string());
                }
            }
        }
        true
    }
}

/// Spring: `org.springframework.util.AntPathMatcher`: `?` one character, `*` zero or more
/// characters within a segment, `**` zero or more segments, `{name}` / `{name:regex}`
/// variables. The separator is configurable (`.` for dot-separated destinations).
pub struct AntPathMatcher {
    path_separator: String,
    case_sensitive: bool,
    trim_tokens: bool,
    cache: RwLock<HashMap<String, Arc<StringMatcher>>>,
}

impl Default for AntPathMatcher {
    fn default() -> Self {
        Self::new()
    }
}

const WILDCARD_CHARS: [char; 3] = ['*', '?', '{'];

impl AntPathMatcher {
    /// Spring: `AntPathMatcher.DEFAULT_PATH_SEPARATOR`.
    pub const DEFAULT_PATH_SEPARATOR: &'static str = "/";

    /// Spring: `new AntPathMatcher()`.
    pub fn new() -> Self {
        Self::with_separator(Self::DEFAULT_PATH_SEPARATOR)
    }

    /// Spring: `new AntPathMatcher(pathSeparator)`.
    pub fn with_separator(separator: &str) -> Self {
        AntPathMatcher {
            path_separator: separator.to_string(),
            case_sensitive: true,
            trim_tokens: false,
            cache: RwLock::new(HashMap::new()),
        }
    }

    /// Spring: `setCaseSensitive`.
    pub fn set_case_sensitive(&mut self, v: bool) {
        self.case_sensitive = v;
        self.cache
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Spring: `setTrimTokens`.
    pub fn set_trim_tokens(&mut self, v: bool) {
        self.trim_tokens = v;
    }

    /// The separator.
    pub fn path_separator(&self) -> &str {
        &self.path_separator
    }

    fn tokenize(&self, path: &str) -> Vec<String> {
        // Spring: `StringUtils.tokenizeToStringArray` with every separator char a delimiter.
        let delims: Vec<char> = self.path_separator.chars().collect();
        path.split(|c| delims.contains(&c))
            .map(|t| if self.trim_tokens { t.trim() } else { t })
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn matcher(&self, pattern: &str) -> Arc<StringMatcher> {
        if let Some(m) = self
            .cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(pattern)
        {
            return m.clone();
        }
        let m = Arc::new(StringMatcher::new(
            pattern,
            &self.path_separator,
            self.case_sensitive,
        ));
        let mut c = self.cache.write().unwrap_or_else(|e| e.into_inner());
        if c.len() < 65536 {
            c.insert(pattern.to_string(), m.clone());
        }
        m
    }

    fn match_strings(
        &self,
        pattern: &str,
        s: &str,
        vars: &mut Option<&mut HashMap<String, String>>,
    ) -> bool {
        self.matcher(pattern)
            .matches(s, self.case_sensitive, vars.as_deref_mut())
    }

    fn is_potential_match(&self, path: &str, patt_dirs: &[String]) -> bool {
        if self.trim_tokens {
            return true;
        }
        let path_b: Vec<char> = path.chars().collect();
        let sep: Vec<char> = self.path_separator.chars().collect();
        let mut pos = 0usize;
        for patt_dir in patt_dirs {
            // skipSeparator
            while pos + sep.len() <= path_b.len() && path_b[pos..pos + sep.len()] == sep[..] {
                pos += sep.len();
            }
            // skipSegment
            let pd: Vec<char> = patt_dir.chars().collect();
            let mut skipped = 0usize;
            for &c in &pd {
                if WILDCARD_CHARS.contains(&c) {
                    break;
                }
                let cur = pos + skipped;
                if cur >= path_b.len() {
                    skipped = 0;
                    break;
                }
                if c == path_b[cur] {
                    skipped += 1;
                }
            }
            if skipped < pd.len() {
                return skipped > 0 || pd.first().is_some_and(|c| WILDCARD_CHARS.contains(c));
            }
            pos += skipped;
        }
        true
    }

    /// Spring: `doMatch`.
    fn do_match(
        &self,
        pattern: &str,
        path: &str,
        full_match: bool,
        mut vars: Option<&mut HashMap<String, String>>,
    ) -> bool {
        let sep = self.path_separator.as_str();
        if path.starts_with(sep) != pattern.starts_with(sep) {
            return false;
        }
        let patt_dirs = self.tokenize(pattern);
        if full_match && self.case_sensitive && !self.is_potential_match(path, &patt_dirs) {
            return false;
        }
        let path_dirs = self.tokenize(path);
        let (mut ps, mut pe) = (0isize, patt_dirs.len() as isize - 1);
        let (mut ts, mut te) = (0isize, path_dirs.len() as isize - 1);

        while ps <= pe && ts <= te {
            let pd = &patt_dirs[ps as usize];
            if pd == "**" {
                break;
            }
            if !self.match_strings(pd, &path_dirs[ts as usize], &mut vars) {
                return false;
            }
            ps += 1;
            ts += 1;
        }

        if ts > te {
            if ps > pe {
                return pattern.ends_with(sep) == path.ends_with(sep);
            }
            if !full_match {
                return true;
            }
            if ps == pe && patt_dirs[ps as usize] == "*" && path.ends_with(sep) {
                return true;
            }
            return (ps..=pe).all(|i| patt_dirs[i as usize] == "**");
        } else if ps > pe {
            return false;
        } else if !full_match && patt_dirs[ps as usize] == "**" {
            return true;
        }

        while ps <= pe && ts <= te {
            let pd = &patt_dirs[pe as usize];
            if pd == "**" {
                break;
            }
            if !self.match_strings(pd, &path_dirs[te as usize], &mut vars) {
                return false;
            }
            if pe == patt_dirs.len() as isize - 1 && pattern.ends_with(sep) != path.ends_with(sep) {
                return false;
            }
            pe -= 1;
            te -= 1;
        }
        if ts > te {
            return (ps..=pe).all(|i| patt_dirs[i as usize] == "**");
        }

        while ps != pe && ts <= te {
            let mut tmp = -1isize;
            for i in (ps + 1)..=pe {
                if patt_dirs[i as usize] == "**" {
                    tmp = i;
                    break;
                }
            }
            if tmp == ps + 1 {
                ps += 1;
                continue;
            }
            let pat_len = tmp - ps - 1;
            let str_len = te - ts + 1;
            let mut found = -1isize;
            'outer: for i in 0..=(str_len - pat_len) {
                for j in 0..pat_len {
                    let sub_pat = &patt_dirs[(ps + j + 1) as usize];
                    let sub_str = &path_dirs[(ts + i + j) as usize];
                    if !self.match_strings(sub_pat, sub_str, &mut vars) {
                        continue 'outer;
                    }
                }
                found = ts + i;
                break;
            }
            if found == -1 {
                return false;
            }
            ps = tmp;
            ts = found + pat_len;
        }
        (ps..=pe).all(|i| patt_dirs[i as usize] == "**")
    }

    /// Spring: `matchStart`.
    pub fn match_start(&self, pattern: &str, path: &str) -> bool {
        self.do_match(pattern, path, false, None)
    }

    fn concat(&self, p1: &str, p2: &str) -> String {
        let sep = &self.path_separator;
        let e = p1.ends_with(sep.as_str());
        let s = p2.starts_with(sep.as_str());
        if e && s {
            format!("{p1}{}", &p2[sep.len()..])
        } else if e || s {
            format!("{p1}{p2}")
        } else {
            format!("{p1}{sep}{p2}")
        }
    }
}

#[derive(Default)]
struct PatternInfo {
    uri_vars: i32,
    single_wildcards: i32,
    double_wildcards: i32,
    catch_all: bool,
    prefix: bool,
    length: usize,
}

impl PatternInfo {
    fn new(pattern: &str, sep: &str) -> Self {
        let mut p = PatternInfo::default();
        let c: Vec<char> = pattern.chars().collect();
        let mut pos = 0;
        while pos < c.len() {
            if c[pos] == '{' {
                p.uri_vars += 1;
                pos += 1;
            } else if c[pos] == '*' {
                if pos + 1 < c.len() && c[pos + 1] == '*' {
                    p.double_wildcards += 1;
                    pos += 2;
                } else if pos > 0 && c[pos - 1..].iter().collect::<String>() != ".*" {
                    p.single_wildcards += 1;
                    pos += 1;
                } else {
                    pos += 1;
                }
            } else {
                pos += 1;
            }
        }
        p.catch_all = pattern == format!("{sep}**");
        p.prefix = !p.catch_all && pattern.ends_with(&format!("{sep}**"));
        p.length = if p.uri_vars == 0 {
            pattern.chars().count()
        } else {
            let re = Regex::new(r"\{[^/]+?\}").expect("static regex");
            re.replace_all(pattern, "#").chars().count()
        };
        p
    }
    fn total(&self) -> i32 {
        self.uri_vars + self.single_wildcards + 2 * self.double_wildcards
    }
}

impl PathMatcher for AntPathMatcher {
    fn is_pattern(&self, path: &str) -> bool {
        let mut uri_var = false;
        for c in path.chars() {
            if c == '*' || c == '?' {
                return true;
            }
            if c == '{' {
                uri_var = true;
                continue;
            }
            if c == '}' && uri_var {
                return true;
            }
        }
        false
    }

    fn matches(&self, pattern: &str, path: &str) -> bool {
        self.do_match(pattern, path, true, None)
    }

    fn combine(&self, p1: &str, p2: &str) -> String {
        let has = |s: &str| !s.trim().is_empty();
        if !has(p1) && !has(p2) {
            return String::new();
        }
        if !has(p1) {
            return p2.to_string();
        }
        if !has(p2) {
            return p1.to_string();
        }
        let p1_var = p1.contains('{');
        if p1 != p2 && !p1_var && self.matches(p1, p2) {
            return p2.to_string();
        }
        let sep = &self.path_separator;
        if p1.ends_with(&format!("{sep}*")) {
            return self.concat(&p1[..p1.len() - 2], p2);
        }
        if p1.ends_with(&format!("{sep}**")) {
            return self.concat(p1, p2);
        }
        let star_dot = p1.find("*.");
        if p1_var || star_dot.is_none() || sep == "." {
            return self.concat(p1, p2);
        }
        let ext1 = &p1[star_dot.unwrap_or(0) + 1..];
        let (file2, ext2) = match p2.find('.') {
            None => (p2, ""),
            Some(i) => (&p2[..i], &p2[i..]),
        };
        let ext1_all = ext1 == ".*" || ext1.is_empty();
        let ext2_all = ext2 == ".*" || ext2.is_empty();
        if !ext1_all && !ext2_all {
            // Spring throws IllegalArgumentException("Cannot combine patterns").
            return self.concat(p1, p2);
        }
        format!("{file2}{}", if ext1_all { ext2 } else { ext1 })
    }

    fn extract_uri_template_variables(&self, pattern: &str, path: &str) -> HashMap<String, String> {
        let mut vars = HashMap::new();
        self.do_match(pattern, path, true, Some(&mut vars));
        vars
    }

    /// Spring: `AntPatternComparator#compare`.
    fn compare_patterns(&self, path: &str, p1: &str, p2: &str) -> Ordering {
        let sep = &self.path_separator;
        let i1 = PatternInfo::new(p1, sep);
        let i2 = PatternInfo::new(p2, sep);
        if i1.catch_all && i2.catch_all {
            return Ordering::Equal;
        } else if i1.catch_all {
            return Ordering::Greater;
        } else if i2.catch_all {
            return Ordering::Less;
        }
        let e1 = p1 == path;
        let e2 = p2 == path;
        if e1 && e2 {
            return Ordering::Equal;
        } else if e1 {
            return Ordering::Less;
        } else if e2 {
            return Ordering::Greater;
        }
        if i1.prefix && i2.prefix {
            return i2.length.cmp(&i1.length);
        } else if i1.prefix && i2.double_wildcards == 0 {
            return Ordering::Greater;
        } else if i2.prefix && i1.double_wildcards == 0 {
            return Ordering::Less;
        }
        if i1.total() != i2.total() {
            return i1.total().cmp(&i2.total());
        }
        if i1.length != i2.length {
            return i2.length.cmp(&i1.length);
        }
        if i1.single_wildcards != i2.single_wildcards {
            return i1.single_wildcards.cmp(&i2.single_wildcards);
        }
        i1.uri_vars.cmp(&i2.uri_vars)
    }
}
