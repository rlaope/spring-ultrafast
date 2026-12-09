//! Backtracking interpreter over UTF-16. It operates on the syntax tree and
//! exposes only native match snapshots while the Java adapter is unregistered.
use super::syntax::{
    Assertion, CASE_INSENSITIVE, DOTALL, Dialect, Expr, MULTILINE, Pattern, Repetition, Set,
    UNICODE_CASE, UNICODE_CLASSES, UNIX_LINES,
};

#[cfg(not(feature = "jdk-regex-data"))]
use super::syntax::CANON_EQ;
#[cfg(feature = "jdk-regex-data")]
use super::{canonical, grapheme};

const MAX_STEPS: usize = 1_000_000;
const MAX_PENDING: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Capture {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Eq, PartialEq)]
pub struct MatchResult {
    pub captures: Vec<Option<Capture>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunError {
    Unsupported(&'static str),
    BacktrackingLimit,
    InvalidTree,
}

type Run<T> = Result<T, RunError>;

pub struct Engine<'p> {
    pattern: &'p Pattern,
    dialect: Dialect,
}

impl<'p> Engine<'p> {
    pub fn new(pattern: &'p Pattern, dialect: Dialect) -> Run<Self> {
        #[cfg(not(feature = "jdk-regex-data"))]
        if pattern.flags & CANON_EQ != 0 {
            return Err(RunError::Unsupported("canonical equivalence"));
        }
        validate(&pattern.root)?;
        Ok(Self { pattern, dialect })
    }

    pub fn matches(&self, input: &[u16]) -> Run<Option<MatchResult>> {
        let mut vm = Vm::new(input, self.dialect);
        self.at(&mut vm, 0, Some(input.len()))
    }

    pub fn find(&self, input: &[u16]) -> Run<Vec<MatchResult>> {
        let mut vm = Vm::new(input, self.dialect);
        let mut results = Vec::new();
        let mut position = 0;
        while position <= input.len() {
            if let Some(result) = self.at(&mut vm, position, None)? {
                let whole = result.captures[0].ok_or(RunError::InvalidTree)?;
                vm.previous_end = whole.end;
                results.push(result);
                // A zero-length result advances one UTF-16 unit, not one code
                // point. A following match can start on the low surrogate.
                position = whole.end + usize::from(whole.start == whole.end);
            } else {
                position += if self.pattern.codepoint_starts {
                    point_at(input, position).map_or(1, |(_, width)| width)
                } else {
                    1
                };
            }
        }
        Ok(results)
    }

    pub fn split<'i>(&self, input: &'i [u16], limit: i32) -> Run<Vec<&'i [u16]>> {
        if limit == 1 {
            return Ok(vec![input]);
        }
        let mut parts = Vec::new();
        let mut cursor = 0;
        for result in self.find(input)? {
            let whole = result.captures[0].ok_or(RunError::InvalidTree)?;
            if whole.start == 0 && whole.end == 0 {
                continue;
            }
            parts.push(&input[cursor..whole.start]);
            cursor = whole.end;
            if limit > 0 && parts.len() == limit as usize - 1 {
                break;
            }
        }
        if parts.is_empty() {
            return Ok(vec![input]);
        }
        parts.push(&input[cursor..]);
        if limit == 0 {
            while parts.last().is_some_and(|last| last.is_empty()) {
                parts.pop();
            }
        }
        Ok(parts)
    }

    fn at(
        &self,
        vm: &mut Vm<'_>,
        start: usize,
        required_end: Option<usize>,
    ) -> Run<Option<MatchResult>> {
        let initial = State {
            position: start,
            captures: vec![None; self.pattern.groups + 1],
            work: vec![Task::Node(&self.pattern.root)],
        };
        Ok(vm.search(initial, required_end)?.map(|mut state| {
            state.captures[0] = Some(Capture {
                start,
                end: state.position,
            });
            MatchResult {
                captures: state.captures,
            }
        }))
    }
}

fn validate_flags(_flags: i32) -> Run<()> {
    #[cfg(not(feature = "jdk-regex-data"))]
    if _flags & CANON_EQ != 0 {
        return Err(RunError::Unsupported("canonical equivalence"));
    }
    #[cfg(not(feature = "jdk-regex-data"))]
    if _flags & UNICODE_CLASSES != 0 {
        return Err(RunError::Unsupported("Unicode character classes"));
    }
    #[cfg(not(feature = "jdk-regex-data"))]
    if _flags & UNICODE_CASE != 0 && _flags & CASE_INSENSITIVE != 0 {
        return Err(RunError::Unsupported("Unicode case folding"));
    }
    Ok(())
}

fn validate_set(set: &Set) -> Run<()> {
    match set {
        Set::Not(set) => validate_set(set),
        Set::Union(sets) | Set::Intersection(sets) => sets.iter().try_for_each(validate_set),
        Set::Property(_) | Set::NamedChar(_) => {
            Err(RunError::Unsupported("Unicode property/name lookup"))
        }
        _ => Ok(()),
    }
}

fn validate(expr: &Expr) -> Run<()> {
    match expr {
        Expr::Char(set, f) => {
            validate_flags(*f)?;
            validate_set(set)
        }
        #[cfg(not(feature = "jdk-regex-data"))]
        Expr::Assert(Assertion::GraphemeBoundary, _) | Expr::Grapheme => {
            Err(RunError::Unsupported("grapheme boundaries"))
        }
        Expr::Dot(f) | Expr::Assert(_, f) | Expr::BackRef { flags: f, .. } => validate_flags(*f),
        Expr::Alt(items) | Expr::Seq(items) => items.iter().try_for_each(validate),
        Expr::Group { body, .. } | Expr::Repeat { body, .. } | Expr::Look { body, .. } => {
            validate(body)
        }
        _ => Ok(()),
    }
}

#[derive(Clone, Copy)]
struct Repeater<'p> {
    body: &'p Expr,
    min: usize,
    max: Option<usize>,
    order: Repetition,
    count: usize,
}

#[derive(Clone, Copy)]
enum Task<'p> {
    Node(&'p Expr),
    CloseCapture { capture: usize, start: usize },
    Repeat(Repeater<'p>),
    AfterRepeat { rule: Repeater<'p>, start: usize },
}

#[derive(Clone)]
struct State<'p> {
    position: usize,
    captures: Vec<Option<Capture>>,
    work: Vec<Task<'p>>,
}

impl<'p> State<'p> {
    fn scoped(&self, position: usize, task: Task<'p>) -> Self {
        Self {
            position,
            captures: self.captures.clone(),
            work: vec![task],
        }
    }

    fn use_snapshot(&mut self, snapshot: Self) {
        self.position = snapshot.position;
        self.captures = snapshot.captures;
    }
}

struct Vm<'i> {
    input: &'i [u16],
    previous_end: usize,
    steps: usize,
    dialect: Dialect,
}

impl<'i> Vm<'i> {
    fn new(input: &'i [u16], dialect: Dialect) -> Self {
        Self {
            input,
            previous_end: 0,
            steps: 0,
            dialect,
        }
    }

    fn search<'p>(
        &mut self,
        initial: State<'p>,
        required_end: Option<usize>,
    ) -> Run<Option<State<'p>>> {
        let mut revisits = vec![initial];
        while let Some(mut state) = revisits.pop() {
            'next: loop {
                self.steps += 1;
                if self.steps > MAX_STEPS || revisits.len() > MAX_PENDING {
                    return Err(RunError::BacktrackingLimit);
                }
                let Some(task) = state.work.pop() else {
                    if required_end.is_none_or(|end| end == state.position) {
                        return Ok(Some(state));
                    }
                    break;
                };
                match task {
                    Task::CloseCapture { capture, start } => {
                        let slot = state
                            .captures
                            .get_mut(capture)
                            .ok_or(RunError::InvalidTree)?;
                        *slot = Some(Capture {
                            start,
                            end: state.position,
                        });
                    }
                    Task::Repeat(rule) => {
                        if rule.max == Some(rule.count) {
                            continue;
                        }
                        let start = state.position;
                        let can_stop = rule.count >= rule.min;
                        if can_stop && rule.order == Repetition::Lazy {
                            let mut extend = state.clone();
                            extend.work.push(Task::AfterRepeat { rule, start });
                            extend.work.push(Task::Node(rule.body));
                            revisits.push(extend);
                            continue;
                        } else if can_stop {
                            revisits.push(state.clone());
                        }
                        state.work.push(Task::AfterRepeat { rule, start });
                        state.work.push(Task::Node(rule.body));
                    }
                    Task::AfterRepeat { mut rule, start } => {
                        rule.count += 1;
                        if start != state.position || rule.count < rule.min {
                            state.work.push(Task::Repeat(rule));
                        }
                    }
                    Task::Node(expr) => match expr {
                        Expr::Empty => {}
                        Expr::Seq(nodes) => state.work.extend(nodes.iter().rev().map(Task::Node)),
                        Expr::Alt(nodes) => {
                            let Some((first, more)) = nodes.split_first() else {
                                break;
                            };
                            if revisits.len().saturating_add(more.len()) > MAX_PENDING {
                                return Err(RunError::BacktrackingLimit);
                            }
                            for node in more.iter().rev() {
                                let mut next = state.clone();
                                next.work.push(Task::Node(node));
                                revisits.push(next);
                            }
                            state.work.push(Task::Node(first));
                        }
                        Expr::Char(set, flags) => {
                            let Some((cp, width)) = point_at(self.input, state.position) else {
                                break;
                            };
                            if !member(set, cp, *flags) {
                                break;
                            }
                            state.position += width;
                        }
                        #[cfg(feature = "jdk-regex-data")]
                        Expr::CanonicalClass(set, flags) => {
                            let ends = self.canonical_ends(state.position, set, *flags)?;
                            let Some((&longest, shorter)) = ends.split_last() else {
                                break;
                            };
                            for &end in shorter {
                                let mut alternative = state.clone();
                                alternative.position = end;
                                revisits.push(alternative);
                            }
                            state.position = longest;
                        }
                        Expr::Dot(flags) => {
                            let Some((cp, width)) = point_at(self.input, state.position) else {
                                break;
                            };
                            if flags & DOTALL == 0 && terminator(cp, *flags) {
                                break;
                            }
                            state.position += width;
                        }
                        Expr::LineBreak => {
                            let Some((cp, width)) = point_at(self.input, state.position) else {
                                break;
                            };
                            if !vertical(cp) {
                                break;
                            }
                            state.position += width;
                            if cp == 13 && self.input.get(state.position) == Some(&10) {
                                // The public syntax is CRLF | [vertical whitespace].
                                revisits.push(state.clone());
                                state.position += 1;
                            }
                        }
                        Expr::Assert(kind, flags) => {
                            if !self.asserts(*kind, *flags, state.position)? {
                                break;
                            }
                        }
                        Expr::Grapheme => {
                            #[cfg(not(feature = "jdk-regex-data"))]
                            return Err(RunError::Unsupported("grapheme boundaries"));
                            #[cfg(feature = "jdk-regex-data")]
                            {
                                let next = grapheme::next_units(self.input, state.position);
                                if next == state.position {
                                    break;
                                }
                                state.position = next;
                            }
                        }
                        Expr::BackRef { capture, flags } => {
                            let Some(reference) = state.captures.get(*capture).copied().flatten()
                            else {
                                break;
                            };
                            let len = reference.end - reference.start;
                            let Some(actual) = self
                                .input
                                .get(state.position..state.position.saturating_add(len))
                            else {
                                break;
                            };
                            if !same_units(
                                &self.input[reference.start..reference.end],
                                actual,
                                *flags,
                            ) {
                                break;
                            }
                            state.position += len;
                        }
                        Expr::Group {
                            capture,
                            atomic,
                            body,
                        } => {
                            if let Some(capture) = capture {
                                state.work.push(Task::CloseCapture {
                                    capture: *capture,
                                    start: state.position,
                                });
                            }
                            if *atomic {
                                let Some(snapshot) = self
                                    .search(state.scoped(state.position, Task::Node(body)), None)?
                                else {
                                    break;
                                };
                                state.use_snapshot(snapshot);
                            } else {
                                state.work.push(Task::Node(body));
                            }
                        }
                        Expr::Look {
                            ahead,
                            positive,
                            body,
                        } => {
                            let at = state.position;
                            if *ahead {
                                let snapshot =
                                    self.search(state.scoped(at, Task::Node(body)), None)?;
                                match (positive, snapshot) {
                                    (true, Some(snapshot)) => state.captures = snapshot.captures,
                                    (false, None) => {}
                                    _ => break,
                                }
                            } else {
                                for start in (0..=at).rev() {
                                    if let Some(snapshot) = self
                                        .search(state.scoped(start, Task::Node(body)), Some(at))?
                                    {
                                        if !positive {
                                            break 'next;
                                        }
                                        state.captures = snapshot.captures;
                                        continue 'next;
                                    }
                                }
                                if *positive {
                                    break;
                                }
                            }
                        }
                        Expr::Repeat {
                            body,
                            min,
                            max,
                            order,
                        } => {
                            let rule = Repeater {
                                body,
                                min: *min,
                                max: *max,
                                order: *order,
                                count: 0,
                            };
                            if *order == Repetition::Possessive {
                                let greedy = Repeater {
                                    order: Repetition::Greedy,
                                    ..rule
                                };
                                let Some(snapshot) = self.search(
                                    state.scoped(state.position, Task::Repeat(greedy)),
                                    None,
                                )?
                                else {
                                    break;
                                };
                                state.use_snapshot(snapshot);
                            } else {
                                state.work.push(Task::Repeat(rule));
                            }
                        }
                    },
                }
            }
        }
        Ok(None)
    }

    #[cfg(feature = "jdk-regex-data")]
    fn canonical_ends(&mut self, start: usize, set: &Set, flags: i32) -> Run<Vec<usize>> {
        let Some((raw, width)) = point_at(self.input, start) else {
            return Ok(Vec::new());
        };
        let end = grapheme::next_units(self.input, start);
        let raw_end = start + width;
        if raw_end == end {
            return Ok(if member(set, raw, flags) {
                vec![end]
            } else {
                Vec::new()
            });
        }
        let legacy = self.dialect.legacy_canonical_classes();
        let mut matches = Vec::new();
        if !legacy && member(set, raw, flags) {
            matches.push(raw_end);
        }
        // Test successively longer prefixes in encounter order; the VM tries
        // the longest first and, on modern JDKs, can revisit shorter matches.
        let mut cursor = raw_end;
        while cursor < end {
            let (_, n) = point_at(self.input, cursor).ok_or(RunError::InvalidTree)?;
            cursor += n;
            self.steps = self.steps.saturating_add(cursor - start);
            if self.steps > MAX_STEPS {
                return Err(RunError::BacktrackingLimit);
            }
            if let Some(cp) = canonical::single_composed(&self.input[start..cursor])
                && member(set, cp, flags)
            {
                matches.push(cursor);
            }
        }
        Ok(matches)
    }

    fn word_boundary(&self, at: usize, _flags: i32) -> bool {
        let left = point_before(self.input, at);
        let right = point_at(self.input, at);
        #[cfg(feature = "jdk-regex-data")]
        {
            let word = |cp, start| {
                if _flags & UNICODE_CLASSES != 0 {
                    super::unicode::builtin('w', _flags, cp)
                } else {
                    (if self.dialect.legacy_word_boundary() {
                        super::unicode::legacy_base(cp)
                    } else {
                        ascii_word(cp)
                    }) || (super::unicode::nonspacing_mark(cp) && self.has_word_base(start))
                }
            };
            left.is_some_and(|(cp, width)| word(cp, at - width))
                != right.is_some_and(|(cp, _)| word(cp, at))
        }
        #[cfg(not(feature = "jdk-regex-data"))]
        {
            left.is_some_and(|(cp, _)| ascii_word(cp))
                != right.is_some_and(|(cp, _)| ascii_word(cp))
        }
    }

    #[cfg(feature = "jdk-regex-data")]
    fn has_word_base(&self, mut at: usize) -> bool {
        while let Some(cp) = at
            .checked_sub(1)
            .and_then(|i| self.input.get(i))
            .copied()
            .map(u32::from)
        {
            if !super::unicode::nonspacing_mark(cp) {
                return super::unicode::legacy_base(cp) && cp != 95;
            }
            at -= 1;
        }
        false
    }

    fn asserts(&self, kind: Assertion, flags: i32, at: usize) -> Run<bool> {
        let len = self.input.len();
        let after = self.input.get(at).copied().map(u32::from);
        let before = at
            .checked_sub(1)
            .and_then(|i| self.input.get(i))
            .copied()
            .map(u32::from);
        let in_crlf = flags & UNIX_LINES == 0 && before == Some(13) && after == Some(10);
        let line_after = after.is_some_and(|c| terminator(c, flags));
        let final_terminator = line_after
            && !in_crlf
            && (at + 1 == len
                || (after == Some(13) && at + 2 == len && self.input.get(at + 1) == Some(&10)));
        Ok(match kind {
            Assertion::BeginInput => at == 0,
            Assertion::EndInput => at == len,
            Assertion::PreviousEnd => at == self.previous_end,
            Assertion::EndOrTerminator => at == len || final_terminator,
            Assertion::BeginLine => {
                if flags & MULTILINE == 0 {
                    at == 0
                } else {
                    at != len
                        && !in_crlf
                        && (at == 0 || before.is_some_and(|c| terminator(c, flags)))
                }
            }
            Assertion::EndLine => {
                at == len
                    || if flags & MULTILINE != 0 {
                        line_after && !in_crlf
                    } else {
                        final_terminator
                    }
            }
            Assertion::WordBoundary | Assertion::NotWordBoundary => {
                #[cfg(not(feature = "jdk-regex-data"))]
                if self.dialect.legacy_word_boundary()
                    && before.into_iter().chain(after).any(|cp| cp >= 128)
                {
                    return Err(RunError::Unsupported(
                        "OpenJDK 17 non-ASCII word boundaries",
                    ));
                }
                let boundary = self.word_boundary(at, flags);
                boundary == (kind == Assertion::WordBoundary)
            }
            Assertion::GraphemeBoundary => {
                #[cfg(not(feature = "jdk-regex-data"))]
                return Err(RunError::Unsupported("grapheme boundaries"));
                #[cfg(feature = "jdk-regex-data")]
                {
                    at == 0
                        || at == len
                        || at >= grapheme::next_units(self.input, self.previous_end)
                }
            }
        })
    }
}

pub(super) fn point_at(input: &[u16], at: usize) -> Option<(u32, usize)> {
    let first = *input.get(at)?;
    if (0xd800..=0xdbff).contains(&first)
        && let Some(&last) = input
            .get(at + 1)
            .filter(|&unit| (0xdc00..=0xdfff).contains(unit))
    {
        Some((
            0x10000 + ((u32::from(first) - 0xd800) << 10) + u32::from(last) - 0xdc00,
            2,
        ))
    } else {
        Some((u32::from(first), 1))
    }
}

fn point_before(input: &[u16], at: usize) -> Option<(u32, usize)> {
    let &last = input.get(at.checked_sub(1)?)?;
    if (0xdc00..=0xdfff).contains(&last)
        && let Some(&first) = at.checked_sub(2).and_then(|i| input.get(i))
        && (0xd800..=0xdbff).contains(&first)
    {
        point_at(input, at - 2)
    } else {
        Some((u32::from(last), 1))
    }
}

fn terminator(cp: u32, flags: i32) -> bool {
    if flags & UNIX_LINES != 0 {
        cp == 10
    } else {
        matches!(cp, 10 | 13 | 133 | 0x2028 | 0x2029)
    }
}

fn vertical(cp: u32) -> bool {
    matches!(cp, 10..=13 | 133 | 0x2028 | 0x2029)
}
fn horizontal(cp: u32) -> bool {
    matches!(
        cp,
        9 | 32 | 0xa0 | 0x1680 | 0x180e | 0x2000..=0x200a | 0x202f | 0x205f | 0x3000
    )
}
fn ascii_word(cp: u32) -> bool {
    matches!(cp, 48..=57 | 65..=90 | 95 | 97..=122)
}

fn member(set: &Set, cp: u32, flags: i32) -> bool {
    let in_range = |lo, hi| {
        let range = lo..=hi;
        if range.contains(&cp) {
            return true;
        }
        if flags & CASE_INSENSITIVE == 0 {
            return false;
        }
        #[cfg(feature = "jdk-regex-data")]
        if flags & UNICODE_CASE != 0 {
            let (upper, fold) = super::unicode::case(cp);
            return range.contains(&upper) || range.contains(&fold);
        }
        cp < 128
            && (range.contains(&u32::from((cp as u8).to_ascii_lowercase()))
                || range.contains(&u32::from((cp as u8).to_ascii_uppercase())))
    };
    match set {
        Set::One(n) => equal_point(*n, cp, flags),
        #[cfg(feature = "jdk-regex-data")]
        Set::Table(id) => super::unicode::contains(*id, cp),
        Set::Range(lo, hi) => in_range(*lo, *hi),
        Set::Not(set) => !member(set, cp, flags),
        Set::Union(sets) => sets.iter().any(|set| member(set, cp, flags)),
        Set::Intersection(sets) => sets.iter().all(|set| member(set, cp, flags)),
        Set::Builtin(code) => {
            let lower = code.to_ascii_lowercase();
            #[cfg(feature = "jdk-regex-data")]
            if matches!(lower, 'd' | 's' | 'w') && flags & UNICODE_CLASSES != 0 {
                return super::unicode::builtin(lower, flags, cp) != code.is_ascii_uppercase();
            }
            let member = match lower {
                'd' => (48..=57).contains(&cp),
                'h' => horizontal(cp),
                's' => matches!(cp, 9..=13 | 32),
                'v' => vertical(cp),
                'w' => ascii_word(cp),
                _ => false,
            };
            member != code.is_ascii_uppercase()
        }
        _ => false, // Rejected by validation before execution.
    }
}

fn same_units(left: &[u16], right: &[u16], flags: i32) -> bool {
    if left == right {
        return true;
    }
    if flags & CASE_INSENSITIVE == 0 {
        return false;
    }
    let mut at = 0;
    while at < left.len() {
        let (l, width) = point_at(left, at).expect("left backreference position");
        let Some((r, other_width)) = point_at(right, at) else {
            return false;
        };
        if width != other_width || !equal_point(l, r, flags) {
            return false;
        }
        at += width;
    }
    true
}

fn equal_point(l: u32, r: u32, flags: i32) -> bool {
    if l == r {
        return true;
    }
    if flags & CASE_INSENSITIVE == 0 {
        return false;
    }
    #[cfg(feature = "jdk-regex-data")]
    if flags & UNICODE_CASE != 0 {
        return super::unicode::case(l).1 == super::unicode::case(r).1;
    }
    l < 128 && r < 128 && (l as u8).eq_ignore_ascii_case(&(r as u8))
}
