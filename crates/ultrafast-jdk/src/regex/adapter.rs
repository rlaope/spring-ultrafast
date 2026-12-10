//! Live Java regex objects and String virtuals over the translated heap.
use std::sync::Arc;

use ultrafast_translate::runtime::{Heap, JavaResult, Thrown, Value};

use super::{
    build_dialect,
    matcher::{Capture, Engine, Input, RunError},
    syntax::{self, Pattern},
};

const PATTERN: &str = "java.util.regex.Pattern";
const MATCHER: &str = "java.util.regex.Matcher";
const SYNTAX_EXCEPTION: &str = "java.util.regex.PatternSyntaxException";
const ARGUMENT: &str = "java.lang.IllegalArgumentException";
const INDEX: &str = "java.lang.IndexOutOfBoundsException";

#[derive(Clone)]
struct Compiled {
    source: Value,
    tree: Arc<Pattern>,
}

#[derive(Clone)]
struct MatchState {
    program: Arc<Pattern>,
    sequence: Value,
    length: usize,
    first: Option<usize>,
    last: usize,
    previous: Option<usize>,
    captures: Vec<Option<Capture>>,
}

impl MatchState {
    fn trace(&self, visit: &mut dyn FnMut(Value)) {
        visit(self.sequence);
    }
}

struct SyntaxFailure {
    source: Value,
    description: Value,
    index: i32,
}

pub fn pattern_type(heap: &mut Heap) {
    heap.set_parents(PATTERN, &["java.lang.Object", "java.io.Serializable"]);
    syntax_type(heap);
}

pub fn matcher_type(heap: &mut Heap) {
    heap.set_parents(
        MATCHER,
        &["java.lang.Object", "java.util.regex.MatchResult"],
    );
}

pub fn syntax_type(heap: &mut Heap) {
    heap.set_parents(SYNTAX_EXCEPTION, &[ARGUMENT]);
}

fn verify(heap: &mut Heap) -> Thrown {
    heap.throw("java.lang.VerifyError")
}

fn string(heap: &mut Heap, value: Value) -> JavaResult<&[u16]> {
    crate::string_units(heap, value)
}

fn compile_tree(heap: &mut Heap, source: Value, flags: i32) -> JavaResult<Arc<Pattern>> {
    if flags & !511 != 0 {
        return Err(heap.throw_with_message(ARGUMENT, &format!("Unknown flag 0x{flags:x}")));
    }
    if source == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.NullPointerException",
            "Cannot invoke \"String.isEmpty()\" because \"this.pattern\" is null",
        ));
    }
    let parsed = syntax::parse(string(heap, source)?, flags, build_dialect());
    let tree = match parsed {
        Ok(tree) => tree,
        Err(syntax::Error::Flags(message)) => {
            return Err(heap.throw_with_message(ARGUMENT, &message));
        }
        Err(syntax::Error::Syntax { index, description }) => {
            return Err(syntax_failure(heap, source, index, &description)?);
        }
        Err(syntax::Error::NestingLimit) => return Err(heap.throw("java.lang.StackOverflowError")),
    };
    Engine::new(&tree, build_dialect()).map_err(|error| run_failure(heap, error))?;
    Ok(Arc::new(tree))
}

fn run_failure(heap: &mut Heap, error: RunError) -> Thrown {
    match error {
        RunError::BacktrackingLimit => heap.throw("java.lang.StackOverflowError"),
        RunError::Callback(thrown) => thrown,
        _ => verify(heap),
    }
}

fn syntax_failure(
    heap: &mut Heap,
    source: Value,
    index: i32,
    description: &str,
) -> JavaResult<Thrown> {
    let mut message: Vec<u16> = description.encode_utf16().collect();
    if index >= 0 {
        message.extend(format!(" near index {index}").encode_utf16());
    }
    message.push(10);
    let units = string(heap, source)?;
    message.extend_from_slice(units);
    if index >= 0 && (index as usize) < units.len() {
        message.push(10);
        message.extend(std::iter::repeat_n(32, index as usize));
        message.push(94);
    }
    syntax_type(heap);
    let description = heap.string(description.encode_utf16().collect());
    let message = heap.string(message);
    let thrown = heap.throw(SYNTAX_EXCEPTION);
    heap.initialize_throwable(thrown.0, message, None)?;
    heap.set_native_traced(
        thrown.0,
        SyntaxFailure {
            source,
            description,
            index,
        },
        |state, visit| {
            visit(state.source);
            visit(state.description);
        },
    )?;
    Ok(thrown)
}

pub fn syntax_description(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<SyntaxFailure>(receiver)?.description)
}

pub fn syntax_source(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<SyntaxFailure>(receiver)?.source)
}

pub fn syntax_index(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(
        heap.native_mut::<SyntaxFailure>(receiver)?.index,
    ))
}

pub fn syntax_message(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.throwable_message(receiver)
}

macro_rules! flag {
    ($name:ident, $value:ident) => {
        pub fn $name(_: &mut Heap) -> JavaResult {
            Ok(Value::Int(syntax::$value))
        }
    };
}

flag!(canon_eq, CANON_EQ);
flag!(case_insensitive, CASE_INSENSITIVE);
flag!(comments, COMMENTS);
flag!(dotall, DOTALL);
flag!(literal, LITERAL);
flag!(multiline, MULTILINE);
flag!(unicode_case, UNICODE_CASE);
flag!(unicode_character_class, UNICODE_CLASSES);
flag!(unix_lines, UNIX_LINES);

pub fn compile(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let (source, flags) = match *args {
        [source] => (source, 0),
        [source, Value::Int(flags)] => (source, flags),
        _ => return Err(verify(heap)),
    };
    let tree = compile_tree(heap, source, flags)?;
    let result = heap.object(PATTERN, &[]);
    heap.set_native_traced(result, Compiled { source, tree }, |state, visit| {
        visit(state.source)
    })?;
    Ok(result)
}

pub fn pattern_source(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Compiled>(receiver)?.source)
}

pub fn flags(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(
        heap.native_mut::<Compiled>(receiver)?.tree.flags,
    ))
}

fn text_length(heap: &mut Heap, sequence: Value) -> JavaResult<usize> {
    if let Some(text) = heap.string_units(sequence) {
        return Ok(text.len());
    }
    if sequence == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.NullPointerException",
            "Cannot invoke \"java.lang.CharSequence.length()\" because \"this.text\" is null",
        ));
    }
    match heap.invoke_virtual(sequence, "length()", &[])? {
        Value::Int(len) if len >= 0 => Ok(len as usize),
        _ => Err(verify(heap)),
    }
}

fn char_at(heap: &mut Heap, sequence: Value, at: usize) -> JavaResult<u16> {
    match heap.invoke_virtual(sequence, "charAt(int)", &[Value::Int(at as i32)])? {
        Value::Char(c) => Ok(c),
        _ => Err(verify(heap)),
    }
}

fn subsection(heap: &mut Heap, sequence: Value, start: usize, end: usize) -> JavaResult {
    if let Some(units) = heap.string_units(sequence) {
        if start == 0 && end == units.len() {
            return Ok(sequence);
        }
        let Some(units) = units.get(start..end).map(<[u16]>::to_vec) else {
            return Err(verify(heap));
        };
        return Ok(if units.is_empty() {
            heap.intern(&[])
        } else {
            heap.string(units)
        });
    }
    let slice = heap.invoke_virtual(
        sequence,
        "subSequence(int,int)",
        &[Value::Int(start as i32), Value::Int(end as i32)],
    )?;
    heap.invoke_virtual(slice, "toString()", &[])
}

fn text_string(heap: &mut Heap, sequence: Value) -> JavaResult {
    if heap.string_units(sequence).is_some() {
        Ok(sequence)
    } else {
        heap.invoke_virtual(sequence, "toString()", &[])
    }
}

impl MatchState {
    fn new(heap: &mut Heap, program: Arc<Pattern>, sequence: Value) -> JavaResult<Self> {
        let length = text_length(heap, sequence)?;
        Ok(Self {
            captures: vec![None; program.groups + 1],
            program,
            sequence,
            length,
            first: None,
            last: 0,
            previous: None,
        })
    }

    fn search(&mut self, heap: &mut Heap, at: usize, whole: bool) -> JavaResult<bool> {
        if !whole && at > self.length {
            self.captures.fill(None);
            return Ok(false);
        }
        let engine = Engine::new(&self.program, build_dialect())
            .map_err(|error| run_failure(heap, error))?;
        let previous = self.previous.unwrap_or(at);
        let result = if let Some(units) = heap.string_units(self.sequence) {
            engine.attempt(Input::Slice(units), at, previous, whole)
        } else {
            // No native-state borrow is held across generated Java callbacks.
            let mut read = |index| char_at(heap, self.sequence, index).map_err(RunError::Callback);
            engine.attempt(
                Input::Live {
                    len: self.length,
                    read: &mut read,
                },
                at,
                previous,
                whole,
            )
        }
        .map_err(|error| run_failure(heap, error))?;
        if let Some(result) = result {
            let range = result.captures[0].ok_or_else(|| verify(heap))?;
            self.first = Some(range.start);
            self.last = range.end;
            self.captures = result.captures;
        } else {
            self.first = None;
            self.captures.fill(None);
        }
        self.previous = Some(self.last);
        Ok(self.first.is_some())
    }

    fn find(&mut self, heap: &mut Heap) -> JavaResult<bool> {
        self.search(
            heap,
            self.last + usize::from(self.first == Some(self.last)),
            false,
        )
    }

    fn range(&self, heap: &mut Heap) -> JavaResult<Capture> {
        let start = self.first.ok_or_else(|| {
            heap.throw_with_message("java.lang.IllegalStateException", "No match found")
        })?;
        Ok(Capture {
            start,
            end: self.last,
        })
    }

    fn group(&self, heap: &mut Heap, args: &[Value]) -> JavaResult<Option<Capture>> {
        let index = match *args {
            [] => {
                self.range(heap)?;
                0
            }
            [Value::Int(i)] => {
                self.range(heap)?;
                if i < 0 || i as usize >= self.captures.len() {
                    return Err(heap.throw_with_message(INDEX, &format!("No group {i}")));
                }
                i as usize
            }
            [name] => {
                if name == Value::Null {
                    return Err(
                        heap.throw_with_message("java.lang.NullPointerException", "Group name")
                    );
                }
                let name = String::from_utf16_lossy(string(heap, name)?);
                self.range(heap)?;
                *self.program.names.get(&name).ok_or_else(|| {
                    heap.throw_with_message(ARGUMENT, &format!("No group with name <{name}>"))
                })?
            }
            _ => return Err(verify(heap)),
        };
        Ok(self.captures[index])
    }
}

pub fn matcher(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [sequence] = *args else {
        return Err(verify(heap));
    };
    let tree = heap.native_mut::<Compiled>(receiver)?.tree.clone();
    let state = MatchState::new(heap, tree, sequence)?;
    let result = heap.object(MATCHER, &[]);
    heap.set_native_traced(result, state, MatchState::trace)?;
    Ok(result)
}

pub fn matches(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let mut state = heap.native_mut::<MatchState>(receiver)?.clone();
    let result = state.search(heap, 0, true)?;
    heap.set_native_traced(receiver, state, MatchState::trace)?;
    Ok(Value::Boolean(result))
}

pub fn find(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let mut state = heap.native_mut::<MatchState>(receiver)?.clone();
    let result = match *args {
        [] => state.find(heap)?,
        [Value::Int(start)] => {
            if start < 0 || start as usize > text_length(heap, state.sequence)? {
                return Err(heap.throw_with_message(INDEX, "Illegal start index"));
            }
            state = MatchState::new(heap, state.program, state.sequence)?;
            state.search(heap, start as usize, false)?
        }
        _ => return Err(verify(heap)),
    };
    heap.set_native_traced(receiver, state, MatchState::trace)?;
    Ok(Value::Boolean(result))
}

pub fn reset(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let current = heap.native_mut::<MatchState>(receiver)?;
    let sequence = match *args {
        [] => current.sequence,
        [sequence] => sequence,
        _ => return Err(verify(heap)),
    };
    let program = current.program.clone();
    let state = MatchState::new(heap, program, sequence)?;
    heap.set_native_traced(receiver, state, MatchState::trace)?;
    Ok(receiver)
}

pub fn group_count(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(
        heap.native_mut::<MatchState>(receiver)?.program.groups as i32,
    ))
}

pub fn group(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let state = heap.native_mut::<MatchState>(receiver)?.clone();
    if let Some(range) = state.group(heap, args)? {
        subsection(heap, state.sequence, range.start, range.end)
    } else {
        Ok(Value::Null)
    }
}

fn bound(heap: &mut Heap, receiver: Value, args: &[Value], end: bool) -> JavaResult {
    let state = heap.native_mut::<MatchState>(receiver)?.clone();
    let cap = if args.is_empty() {
        Some(state.range(heap)?)
    } else {
        state.group(heap, args)?
    };
    Ok(Value::Int(cap.map_or(-1, |c| {
        if end { c.end as i32 } else { c.start as i32 }
    })))
}

pub fn start(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    bound(heap, receiver, args, false)
}

pub fn end(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    bound(heap, receiver, args, true)
}

fn append(
    heap: &mut Heap,
    output: &mut Vec<u16>,
    sequence: Value,
    span: Capture,
) -> JavaResult<()> {
    if let Some(units) = heap.string_units(sequence) {
        if let Some(part) = units.get(span.start..span.end) {
            output.extend_from_slice(part);
            return Ok(());
        }
        return Err(verify(heap));
    }
    for at in span.start..span.end {
        output.push(char_at(heap, sequence, at)?);
    }
    Ok(())
}

fn replacement_units(
    heap: &mut Heap,
    state: &MatchState,
    template: &[u16],
    out: &mut Vec<u16>,
) -> JavaResult<()> {
    let mut at = 0;
    while let Some(&unit) = template.get(at) {
        at += 1;
        match unit {
            92 => {
                out.push(*template.get(at).ok_or_else(|| {
                    heap.throw_with_message(ARGUMENT, "character to be escaped is missing")
                })?);
                at += 1;
            }
            36 => {
                let next = template.get(at).copied().ok_or_else(|| {
                    heap.throw_with_message(
                        ARGUMENT,
                        "Illegal group reference: group index is missing",
                    )
                })?;
                at += 1;
                let group = if next == 123 {
                    let start = at;
                    while matches!(template.get(at), Some(48..=57 | 65..=90 | 97..=122)) {
                        at += 1;
                    }
                    if start == at {
                        return Err(heap.throw_with_message(
                            ARGUMENT,
                            "named capturing group has 0 length name",
                        ));
                    }
                    if template.get(at) != Some(&125) {
                        return Err(heap.throw_with_message(
                            ARGUMENT,
                            "named capturing group is missing trailing '}'",
                        ));
                    }
                    let name = String::from_utf16_lossy(&template[start..at]);
                    at += 1;
                    if name.as_bytes()[0].is_ascii_digit() {
                        return Err(heap.throw_with_message(
                            ARGUMENT,
                            &format!("capturing group name {{{name}}} starts with digit character"),
                        ));
                    }
                    *state.program.names.get(&name).ok_or_else(|| {
                        heap.throw_with_message(ARGUMENT, &format!("No group with name {{{name}}}"))
                    })?
                } else if (48..=57).contains(&next) {
                    let mut group = usize::from(next - 48);
                    while let Some(&digit @ 48..=57) = template.get(at) {
                        let next_group = group
                            .saturating_mul(10)
                            .saturating_add(usize::from(digit - 48));
                        if next_group > state.program.groups {
                            break;
                        }
                        at += 1;
                        group = next_group;
                    }
                    group
                } else {
                    return Err(heap.throw_with_message(ARGUMENT, "Illegal group reference"));
                };
                let capture = state
                    .captures
                    .get(group)
                    .ok_or_else(|| heap.throw_with_message(INDEX, &format!("No group {group}")))?;
                if let Some(cap) = capture {
                    append(heap, out, state.sequence, *cap)?;
                }
            }
            _ => out.push(unit),
        }
    }
    Ok(())
}

fn replace(heap: &mut Heap, state: &mut MatchState, template: Value) -> JavaResult {
    if !state.find(heap)? {
        return text_string(heap, state.sequence);
    }
    if template == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.NullPointerException",
            "Cannot invoke \"String.length()\" because \"replacement\" is null",
        ));
    }
    let template = string(heap, template)?.to_vec();
    let mut out = Vec::new();
    let mut copied = 0;
    loop {
        let cap = state.range(heap)?;
        append(
            heap,
            &mut out,
            state.sequence,
            Capture {
                start: copied,
                end: cap.start,
            },
        )?;
        replacement_units(heap, state, &template, &mut out)?;
        copied = cap.end;
        if !state.find(heap)? {
            break;
        }
    }
    append(
        heap,
        &mut out,
        state.sequence,
        Capture {
            start: copied,
            end: state.length,
        },
    )?;
    Ok(heap.string(out))
}

pub fn matcher_replace_all(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [template] = *args else {
        return Err(verify(heap));
    };
    let current = heap.native_mut::<MatchState>(receiver)?;
    let (program, sequence) = (current.program.clone(), current.sequence);
    let mut state = MatchState::new(heap, program, sequence)?;
    let result = replace(heap, &mut state, template);
    heap.set_native_traced(receiver, state, MatchState::trace)?;
    result
}

pub fn string_replace_all(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [pattern, template] = *args else {
        return Err(verify(heap));
    };
    let program = compile_tree(heap, pattern, 0)?;
    let mut state = MatchState::new(heap, program, receiver)?;
    replace(heap, &mut state, template)
}

pub fn string_matches(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [pattern] = *args else {
        return Err(verify(heap));
    };
    let program = compile_tree(heap, pattern, 0)?;
    let mut state = MatchState::new(heap, program, receiver)?;
    Ok(Value::Boolean(state.search(heap, 0, true)?))
}

fn split(heap: &mut Heap, sequence: Value, program: Arc<Pattern>, limit: i32) -> JavaResult {
    let mut state = MatchState::new(heap, program, sequence)?;
    let mut pieces = Vec::new();
    let mut copied = 0;
    while (limit <= 0 || pieces.len() + 1 < limit as usize) && state.find(heap)? {
        let cap = state.range(heap)?;
        if cap.start == 0 && cap.end == 0 {
            continue;
        }
        pieces.push(subsection(heap, sequence, copied, cap.start)?);
        copied = cap.end;
    }
    if pieces.is_empty() {
        pieces.push(text_string(heap, sequence)?);
    } else {
        pieces.push(subsection(heap, sequence, copied, state.length)?);
        if limit == 0 {
            while pieces
                .last()
                .is_some_and(|&v| heap.string_units(v) == Some(&[]))
            {
                pieces.pop();
            }
        }
    }
    let result = heap.array("java.lang.String", pieces.len() as i32)?;
    for (i, part) in pieces.into_iter().enumerate() {
        heap.array_put(result, i as i32, part)?;
    }
    Ok(result)
}

pub fn pattern_split(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let (sequence, limit) = match *args {
        [sequence] => (sequence, 0),
        [sequence, Value::Int(limit)] => (sequence, limit),
        _ => return Err(verify(heap)),
    };
    let program = heap.native_mut::<Compiled>(receiver)?.tree.clone();
    split(heap, sequence, program, limit)
}

pub fn string_split(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let (pattern, limit) = match *args {
        [pattern] => (pattern, 0),
        [pattern, Value::Int(limit)] => (pattern, limit),
        _ => return Err(verify(heap)),
    };
    let program = compile_tree(heap, pattern, 0)?;
    split(heap, receiver, program, limit)
}
