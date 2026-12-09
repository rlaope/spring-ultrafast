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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RunError {
    Unsupported(&'static str),
    BacktrackingLimit,
    InvalidTree,
    Callback(ultrafast_translate::runtime::Thrown),
}

pub(super) type Run<T> = Result<T, RunError>;

pub(super) enum Input<'a> {
    Slice(&'a [u16]),
    #[cfg(feature = "jdk-regex-data")]
    Live {
        len: usize,
        read: &'a mut dyn FnMut(usize) -> Run<u16>,
    },
}

impl Input<'_> {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Slice(input) => input.len(),
            #[cfg(feature = "jdk-regex-data")]
            Self::Live { len, .. } => *len,
        }
    }

    fn unit(&mut self, at: usize) -> Run<Option<u16>> {
        match self {
            Self::Slice(input) => Ok(input.get(at).copied()),
            #[cfg(feature = "jdk-regex-data")]
            Self::Live { len, read } => (at < *len).then(|| read(at)).transpose(),
        }
    }

    pub(super) fn point(&mut self, at: usize) -> Run<Option<(u32, usize)>> {
        self.point_in(at, self.len())
    }

    fn point_in(&mut self, at: usize, limit: usize) -> Run<Option<(u32, usize)>> {
        if at >= limit {
            return Ok(None);
        }
        let Some(first) = self.unit(at)? else {
            return Ok(None);
        };
        if (0xd800..=0xdbff).contains(&first)
            && at + 1 < limit
            && let Some(last) = self
                .unit(at + 1)?
                .filter(|unit| (0xdc00..=0xdfff).contains(unit))
        {
            return Ok(Some((
                0x10000 + ((u32::from(first) - 0xd800) << 10) + u32::from(last) - 0xdc00,
                2,
            )));
        }
        Ok(Some((u32::from(first), 1)))
    }

    fn before(&mut self, at: usize) -> Run<Option<(u32, usize)>> {
        let Some(index) = at.checked_sub(1) else {
            return Ok(None);
        };
        let Some(last) = self.unit(index)? else {
            return Ok(None);
        };
        if (0xdc00..=0xdfff).contains(&last)
            && let Some(previous) = index.checked_sub(1)
            && let Some(first) = self
                .unit(previous)?
                .filter(|unit| (0xd800..=0xdbff).contains(unit))
        {
            return Ok(Some((
                0x10000 + ((u32::from(first) - 0xd800) << 10) + u32::from(last) - 0xdc00,
                2,
            )));
        }
        Ok(Some((u32::from(last), 1)))
    }

    #[cfg(feature = "jdk-regex-data")]
    fn collect(&mut self, start: usize, end: usize) -> Run<Vec<u16>> {
        if let Self::Slice(input) = self {
            return Ok(input[start..end].to_vec());
        }
        (start..end)
            .map(|at| self.unit(at)?.ok_or(RunError::InvalidTree))
            .collect()
    }
}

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
        self.attempt(Input::Slice(input), 0, 0, true)
    }

    pub(super) fn attempt(
        &self,
        input: Input<'_>,
        start: usize,
        previous_end: usize,
        whole: bool,
    ) -> Run<Option<MatchResult>> {
        let len = input.len();
        let mut vm = Vm::new(input, self.dialect, previous_end);
        if whole {
            self.at(&mut vm, start, Some(len))
        } else {
            self.scan(&mut vm, start)
        }
    }

    fn scan(&self, vm: &mut Vm<'_>, mut position: usize) -> Run<Option<MatchResult>> {
        while position <= vm.input.len() {
            if let Some(result) = self.at(vm, position, None)? {
                return Ok(Some(result));
            }
            position += if self.pattern.codepoint_starts {
                vm.input.point(position)?.map_or(1, |(_, width)| width)
            } else {
                1
            };
        }
        Ok(None)
    }

    pub fn find(&self, input: &[u16]) -> Run<Vec<MatchResult>> {
        let mut vm = Vm::new(Input::Slice(input), self.dialect, 0);
        let mut results = Vec::new();
        let mut position = 0;
        while let Some(result) = self.scan(&mut vm, position)? {
            let whole = result.captures[0].ok_or(RunError::InvalidTree)?;
            vm.previous_end = whole.end;
            results.push(result);
            // A zero-length result advances one UTF-16 unit, not one code
            // point. A following match can start on the low surrogate.
            position = whole.end + usize::from(whole.start == whole.end);
        }
        Ok(results)
    }

    pub fn split<'i>(&self, input: &'i [u16], limit: i32) -> Run<Vec<&'i [u16]>> {
        if limit == 1 {
            return Ok(vec![input]);
        }
        let mut parts = Vec::new();
        let mut cursor = 0;
        let mut vm = Vm::new(Input::Slice(input), self.dialect, 0);
        let mut position = 0;
        while let Some(result) = self.scan(&mut vm, position)? {
            let whole = result.captures[0].ok_or(RunError::InvalidTree)?;
            vm.previous_end = whole.end;
            position = whole.end + usize::from(whole.start == whole.end);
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
    input: Input<'i>,
    previous_end: usize,
    steps: usize,
    dialect: Dialect,
}

impl<'i> Vm<'i> {
    fn new(input: Input<'i>, dialect: Dialect, previous_end: usize) -> Self {
        Self {
            input,
            previous_end,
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
                            let Some((cp, width)) = self.input.point(state.position)? else {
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
                            let Some((cp, width)) = self.input.point(state.position)? else {
                                break;
                            };
                            if flags & DOTALL == 0 && terminator(cp, *flags) {
                                break;
                            }
                            state.position += width;
                        }
                        Expr::LineBreak => {
                            let Some((cp, width)) = self.input.point(state.position)? else {
                                break;
                            };
                            if !vertical(cp) {
                                break;
                            }
                            state.position += width;
                            if cp == 13 && self.input.unit(state.position)? == Some(10) {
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
                                let next = grapheme::next_units(&mut self.input, state.position)?;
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
                            if !self.input.same_units(reference, state.position, *flags)? {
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
        let Some((raw, width)) = self.input.point(start)? else {
            return Ok(Vec::new());
        };
        let end = grapheme::next_units(&mut self.input, start)?;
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
            let (_, n) = self.input.point(cursor)?.ok_or(RunError::InvalidTree)?;
            cursor += n;
            self.steps = self.steps.saturating_add(cursor - start);
            if self.steps > MAX_STEPS {
                return Err(RunError::BacktrackingLimit);
            }
            if let Some(cp) = canonical::single_composed(&self.input.collect(start, cursor)?)
                && member(set, cp, flags)
            {
                matches.push(cursor);
            }
        }
        Ok(matches)
    }

    fn word_boundary(&mut self, at: usize, _flags: i32) -> Run<bool> {
        let left = self.input.before(at)?;
        let right = self.input.point(at)?;
        #[cfg(feature = "jdk-regex-data")]
        {
            let left_word = match left {
                Some((cp, width)) => self.is_word(cp, at - width, _flags)?,
                None => false,
            };
            let right_word = match right {
                Some((cp, _)) => self.is_word(cp, at, _flags)?,
                None => false,
            };
            Ok(left_word != right_word)
        }
        #[cfg(not(feature = "jdk-regex-data"))]
        {
            if self.dialect.legacy_word_boundary()
                && left.into_iter().chain(right).any(|(cp, _)| cp >= 128)
            {
                return Err(RunError::Unsupported(
                    "OpenJDK 17 non-ASCII word boundaries",
                ));
            }
            Ok(left.is_some_and(|(cp, _)| ascii_word(cp))
                != right.is_some_and(|(cp, _)| ascii_word(cp)))
        }
    }

    #[cfg(feature = "jdk-regex-data")]
    fn is_word(&mut self, cp: u32, mut at: usize, flags: i32) -> Run<bool> {
        if flags & UNICODE_CLASSES != 0 {
            return Ok(super::unicode::builtin('w', flags, cp));
        }
        let base = if self.dialect.legacy_word_boundary() {
            super::unicode::legacy_base(cp)
        } else {
            ascii_word(cp)
        };
        if base || !super::unicode::nonspacing_mark(cp) {
            return Ok(base);
        }
        while let Some(index) = at.checked_sub(1) {
            let Some(previous) = self.input.unit(index)?.map(u32::from) else {
                break;
            };
            if !super::unicode::nonspacing_mark(previous) {
                return Ok(super::unicode::legacy_base(previous) && previous != 95);
            }
            at = index;
        }
        Ok(false)
    }

    fn asserts(&mut self, kind: Assertion, flags: i32, at: usize) -> Run<bool> {
        let len = self.input.len();
        Ok(match kind {
            Assertion::BeginInput => at == 0,
            Assertion::EndInput => at == len,
            Assertion::PreviousEnd => at == self.previous_end,
            Assertion::BeginLine if flags & MULTILINE == 0 => at == 0,
            Assertion::BeginLine => {
                if at == len {
                    false
                } else if at == 0 {
                    true
                } else {
                    let before = self.input.unit(at - 1)?.map(u32::from);
                    before.is_some_and(|cp| terminator(cp, flags))
                        && !(before == Some(13) && self.input.unit(at)? == Some(10))
                }
            }
            Assertion::EndLine | Assertion::EndOrTerminator => {
                if at == len {
                    true
                } else {
                    let after = self.input.unit(at)?.map(u32::from);
                    let in_crlf = flags & UNIX_LINES == 0
                        && at > 0
                        && after == Some(10)
                        && self.input.unit(at - 1)? == Some(13);
                    !in_crlf
                        && after.is_some_and(|cp| terminator(cp, flags))
                        && ((kind == Assertion::EndLine && flags & MULTILINE != 0)
                            || at + 1 == len
                            || (after == Some(13)
                                && at + 2 == len
                                && self.input.unit(at + 1)? == Some(10)))
                }
            }
            Assertion::WordBoundary | Assertion::NotWordBoundary => {
                self.word_boundary(at, flags)? == (kind == Assertion::WordBoundary)
            }
            Assertion::GraphemeBoundary => {
                #[cfg(not(feature = "jdk-regex-data"))]
                return Err(RunError::Unsupported("grapheme boundaries"));
                #[cfg(feature = "jdk-regex-data")]
                {
                    at == 0
                        || at == len
                        || at >= grapheme::next_units(&mut self.input, self.previous_end)?
                }
            }
        })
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
            return super::unicode::range_peers(cp)
                .iter()
                .any(|point| range.contains(point));
        }
        cp < 128
            && (range.contains(&u32::from((cp as u8).to_ascii_lowercase()))
                || range.contains(&u32::from((cp as u8).to_ascii_uppercase())))
    };
    match set {
        Set::One(n) => {
            #[cfg(feature = "jdk-regex-data")]
            if flags & (CASE_INSENSITIVE | UNICODE_CASE) == CASE_INSENSITIVE | UNICODE_CASE {
                return *n == cp || super::unicode::literal_peer(*n, cp);
            }
            equal_point(*n, cp, flags)
        }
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

impl Input<'_> {
    fn same_units(&mut self, capture: Capture, start: usize, flags: i32) -> Run<bool> {
        let len = capture.end - capture.start;
        let end = start.saturating_add(len);
        if end > self.len() {
            return Ok(false);
        }
        let mut at = 0;
        while at < len {
            if flags & (CASE_INSENSITIVE | UNICODE_CASE) == CASE_INSENSITIVE | UNICODE_CASE {
                let (left, width) = self
                    .point_in(capture.start + at, capture.end)?
                    .ok_or(RunError::InvalidTree)?;
                let (right, right_width) = self
                    .point_in(start + at, end)?
                    .ok_or(RunError::InvalidTree)?;
                if width != right_width || !equal_point(left, right, flags) {
                    return Ok(false);
                }
                at += width;
            } else {
                let left = self
                    .unit(capture.start + at)?
                    .ok_or(RunError::InvalidTree)?;
                let right = self.unit(start + at)?.ok_or(RunError::InvalidTree)?;
                if !equal_point(u32::from(left), u32::from(right), flags) {
                    return Ok(false);
                }
                at += 1;
            }
        }
        Ok(true)
    }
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
        return super::unicode::fold(l) == super::unicode::fold(r);
    }
    l < 128 && r < 128 && (l as u8).eq_ignore_ascii_case(&(r as u8))
}
