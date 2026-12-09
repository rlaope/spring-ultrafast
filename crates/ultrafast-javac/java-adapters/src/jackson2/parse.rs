use ultrafast_translate::runtime::{Heap, JavaResult, Thrown, Value};

use super::{CONSTRAINT, EOF, Node, PARSE_ERROR, node};

const MAX_DEPTH: usize = 1_000;
const MAX_NUMBER: usize = 1_000;

pub(super) fn read(heap: &mut Heap, text: &[u16]) -> JavaResult {
    let mut parser = Parser { text, at: 0, heap };
    parser.space();
    if parser.peek().is_none() {
        return node(parser.heap, Node::Missing);
    }
    // Jackson 2's default FAIL_ON_TRAILING_TOKENS is false.
    parser.value(0)
}

struct Parser<'a> {
    text: &'a [u16],
    at: usize,
    heap: &'a mut Heap,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u16> {
        self.text.get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(0x9 | 0xa | 0xd | 0x20)) {
            self.at += 1;
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.peek() != Some(u16::from(byte)) {
            return false;
        }
        self.at += 1;
        true
    }

    fn required(&mut self, byte: u8, what: &str) -> JavaResult<()> {
        if self.take(byte) {
            Ok(())
        } else {
            Err(self.error(what))
        }
    }

    fn number_digits(&mut self) -> usize {
        let start = self.at;
        while self.peek().is_some_and(is_digit) {
            self.at += 1;
        }
        self.at - start
    }

    fn error(&mut self, what: &str) -> Thrown {
        let (kind, detail) = match self.peek() {
            None => (EOF, format!("Unexpected end-of-input: {what}")),
            Some(unit) => {
                let glyph = char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER);
                (
                    PARSE_ERROR,
                    format!("Unexpected character ('{glyph}' (code {unit})): {what}"),
                )
            }
        };
        self.fail(kind, &detail)
    }

    fn fail(&mut self, kind: &str, detail: &str) -> Thrown {
        let (mut line, mut column, mut cr) = (1, 1, false);
        for &unit in &self.text[..self.at] {
            match unit {
                0xd => {
                    line += 1;
                    column = 1;
                    cr = true;
                }
                0xa => {
                    if !cr {
                        line += 1;
                    }
                    column = 1;
                    cr = false;
                }
                _ => {
                    column += 1;
                    cr = false;
                }
            }
        }
        let message = format!(
            "{detail}\n at [Source: REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: {line}, column: {column}]"
        );
        self.heap.throw_with_message(kind, &message)
    }

    fn literal(&mut self, word: &[u8]) -> JavaResult<()> {
        for &byte in word {
            self.required(byte, "unrecognized token")?;
        }
        if self.peek().is_some_and(|unit| {
            char::from_u32(u32::from(unit))
                .is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '$'))
        }) {
            return Err(self.error("unrecognized token"));
        }
        Ok(())
    }

    fn value(&mut self, depth: usize) -> JavaResult {
        self.space();
        let value = match self.peek() {
            Some(0x7b | 0x5b) if depth == MAX_DEPTH => {
                return Err(self.fail(
                    CONSTRAINT,
                    "Document nesting depth exceeds the maximum allowed (1000)",
                ));
            }
            Some(0x7b) => self.object(depth + 1)?,
            Some(0x5b) => self.array(depth + 1)?,
            Some(0x22) => {
                let string = self.string(20_000_000)?;
                Node::Text(self.heap.string(string))
            }
            Some(0x74) => {
                self.literal(b"true")?;
                Node::Boolean(true)
            }
            Some(0x66) => {
                self.literal(b"false")?;
                Node::Boolean(false)
            }
            Some(0x6e) => {
                self.literal(b"null")?;
                Node::Null
            }
            Some(unit) if is_digit(unit) || unit == 0x2d => self.number(depth == 0)?,
            _ => return Err(self.error("expected a valid JSON value")),
        };
        node(self.heap, value)
    }

    fn object(&mut self, depth: usize) -> JavaResult<Node> {
        self.at += 1;
        let mut fields: Vec<(Vec<u16>, Value)> = Vec::new();
        self.space();
        if self.take(b'}') {
            return Ok(Node::Object(fields));
        }
        loop {
            self.space();
            let key = self.string(50_000)?;
            self.space();
            self.required(
                b':',
                "was expecting a colon to separate field name and value",
            )?;
            let value = self.value(depth)?;
            if let Some(field) = fields.iter_mut().find(|field| field.0 == key) {
                field.1 = value;
            } else {
                fields.push((key, value));
            }
            self.space();
            if self.take(b'}') {
                return Ok(Node::Object(fields));
            }
            self.required(b',', "was expecting comma to separate Object entries")?;
        }
    }

    fn array(&mut self, depth: usize) -> JavaResult<Node> {
        self.at += 1;
        let mut values = Vec::new();
        self.space();
        if self.take(b']') {
            return Ok(Node::Array(values));
        }
        loop {
            values.push(self.value(depth)?);
            self.space();
            if self.take(b']') {
                return Ok(Node::Array(values));
            }
            self.required(b',', "was expecting comma to separate Array entries")?;
        }
    }

    fn string(&mut self, limit: usize) -> JavaResult<Vec<u16>> {
        self.required(b'"', "was expecting double-quote to start field name")?;
        let mut units = Vec::new();
        loop {
            let Some(unit) = self.peek() else {
                return Err(self.error("was expecting closing quote for a string value"));
            };
            if unit == 0x22 {
                self.at += 1;
                return Ok(units);
            }
            if unit < 0x20 {
                return Err(self.error("unescaped control character in string value"));
            }
            self.at += 1;
            let unit = if unit == 0x5c { self.escape()? } else { unit };
            units.push(unit);
            if units.len() > limit {
                return Err(self.fail(CONSTRAINT, "String length exceeds the maximum allowed"));
            }
        }
    }

    fn escape(&mut self) -> JavaResult<u16> {
        let unit = match self.peek() {
            Some(0x22 | 0x2f | 0x5c) => self.text[self.at],
            Some(0x62) => 0x8,
            Some(0x66) => 0xc,
            Some(0x6e) => 0xa,
            Some(0x72) => 0xd,
            Some(0x74) => 0x9,
            Some(0x75) => {
                self.at += 1;
                let mut value = 0;
                for _ in 0..4 {
                    let digit = match self.peek() {
                        Some(unit @ 0x30..=0x39) => unit - 0x30,
                        Some(unit @ 0x61..=0x66) => unit - 0x61 + 10,
                        Some(unit @ 0x41..=0x46) => unit - 0x41 + 10,
                        _ => {
                            return Err(
                                self.error("expected a hex-digit for character escape sequence")
                            );
                        }
                    };
                    self.at += 1;
                    value = (value << 4) | digit;
                }
                return Ok(value);
            }
            _ => return Err(self.error("unrecognized character escape")),
        };
        self.at += 1;
        Ok(unit)
    }

    fn number(&mut self, root: bool) -> JavaResult<Node> {
        let start = self.at;
        self.take(b'-');
        if self.take(b'0') {
            if self.peek().is_some_and(is_digit) {
                return Err(self.error("leading zeroes not allowed"));
            }
        } else if self.number_digits() == 0 {
            return Err(self.error("expected digit (0-9) to follow minus sign"));
        }
        let mut floating = self.take(b'.');
        if floating && self.number_digits() == 0 {
            return Err(self.error("decimal point not followed by a digit"));
        }
        if self.take(b'e') || self.take(b'E') {
            floating = true;
            if !self.take(b'+') {
                self.take(b'-');
            }
            if self.number_digits() == 0 {
                return Err(self.error("exponent indicator not followed by a digit"));
            }
        }
        if root
            && self
                .peek()
                .is_some_and(|unit| !matches!(unit, 0x9 | 0xa | 0xd | 0x20))
        {
            return Err(self.error("Expected space separating root-level values"));
        }
        if self.at - start > MAX_NUMBER {
            return Err(self.fail(
                CONSTRAINT,
                "Number value length exceeds the maximum allowed (1000)",
            ));
        }
        let text: String = self.text[start..self.at]
            .iter()
            .map(|&unit| char::from(unit as u8))
            .collect();
        if floating {
            return text
                .parse::<f64>()
                .map(Node::Double)
                .map_err(|_| self.error("invalid floating-point value"));
        }
        if let Ok(value) = text.parse::<i32>() {
            return Ok(Node::Int(value));
        }
        if let Ok(value) = text.parse::<i64>() {
            return Ok(Node::Long(value));
        }
        Ok(Node::Big(text))
    }
}

fn is_digit(unit: u16) -> bool {
    (0x30..=0x39).contains(&unit)
}
