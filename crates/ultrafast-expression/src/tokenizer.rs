//! Lexer. Spring: `org.springframework.expression.spel.standard.Tokenizer`, `Token`, `TokenKind`.
//!
//! Positions are character offsets into the expression (Java `char` indexes for BMP text).

use std::fmt;

use crate::error::{ExpressionException, Insert, SpelMessage, SpelResult};

/// Spring: `TokenKind`. The declaration order matters (`DIV..=NOT` may double as identifiers).
#[allow(non_camel_case_types, missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TokenKind {
    LITERAL_INT,
    LITERAL_LONG,
    LITERAL_HEXINT,
    LITERAL_HEXLONG,
    LITERAL_STRING,
    LITERAL_REAL,
    LITERAL_REAL_FLOAT,
    LPAREN,
    RPAREN,
    COMMA,
    IDENTIFIER,
    COLON,
    HASH,
    RSQUARE,
    LSQUARE,
    LCURLY,
    RCURLY,
    DOT,
    PLUS,
    STAR,
    MINUS,
    SELECT_FIRST,
    SELECT_LAST,
    QMARK,
    PROJECT,
    DIV,
    GE,
    GT,
    LE,
    LT,
    EQ,
    NE,
    MOD,
    NOT,
    ASSIGN,
    INSTANCEOF,
    MATCHES,
    BETWEEN,
    SELECT,
    POWER,
    ELVIS,
    SAFE_NAVI,
    BEAN_REF,
    FACTORY_BEAN_REF,
    SYMBOLIC_OR,
    SYMBOLIC_AND,
    INC,
    DEC,
}

impl TokenKind {
    /// The fixed characters of the token, empty for payload tokens.
    pub fn token_chars(self) -> &'static str {
        use TokenKind::*;
        match self {
            LPAREN => "(",
            RPAREN => ")",
            COMMA => ",",
            COLON => ":",
            HASH => "#",
            RSQUARE => "]",
            LSQUARE => "[",
            LCURLY => "{",
            RCURLY => "}",
            DOT => ".",
            PLUS => "+",
            STAR => "*",
            MINUS => "-",
            SELECT_FIRST => "^[",
            SELECT_LAST => "$[",
            QMARK => "?",
            PROJECT => "![",
            DIV => "/",
            GE => ">=",
            GT => ">",
            LE => "<=",
            LT => "<",
            EQ => "==",
            NE => "!=",
            MOD => "%",
            NOT => "!",
            ASSIGN => "=",
            INSTANCEOF => "instanceof",
            MATCHES => "matches",
            BETWEEN => "between",
            SELECT => "?[",
            POWER => "^",
            ELVIS => "?:",
            SAFE_NAVI => "?.",
            BEAN_REF => "@",
            FACTORY_BEAN_REF => "&",
            SYMBOLIC_OR => "||",
            SYMBOLIC_AND => "&&",
            INC => "++",
            DEC => "--",
            _ => "",
        }
    }

    /// Spring: `TokenKind#hasPayload`.
    pub fn has_payload(self) -> bool {
        self.token_chars().is_empty()
    }

    /// Spring: `TokenKind#getLength`.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(self) -> usize {
        self.token_chars().chars().count()
    }

    /// The Java enum constant name (`NOT`, `LITERAL_STRING`).
    pub fn name(self) -> String {
        format!("{self:?}")
    }

    fn alternative(name: &str) -> Option<TokenKind> {
        Some(match name {
            "DIV" => TokenKind::DIV,
            "EQ" => TokenKind::EQ,
            "GE" => TokenKind::GE,
            "GT" => TokenKind::GT,
            "LE" => TokenKind::LE,
            "LT" => TokenKind::LT,
            "MOD" => TokenKind::MOD,
            "NE" => TokenKind::NE,
            "NOT" => TokenKind::NOT,
            _ => return None,
        })
    }
}

impl fmt::Display for TokenKind {
    /// Spring: `TokenKind#toString` — `NOT(!)` or `LITERAL_STRING`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let chars = self.token_chars();
        if chars.is_empty() {
            write!(f, "{self:?}")
        } else {
            write!(f, "{self:?}({chars})")
        }
    }
}

/// Spring: `org.springframework.expression.spel.standard.Token`.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// The kind.
    pub kind: TokenKind,
    /// Payload text (identifiers, literals, alternative operator names).
    pub data: Option<String>,
    /// Start offset.
    pub start_pos: i32,
    /// End offset (exclusive).
    pub end_pos: i32,
}

impl Token {
    /// A token without payload.
    pub fn new(kind: TokenKind, start_pos: i32, end_pos: i32) -> Self {
        Token {
            kind,
            data: None,
            start_pos,
            end_pos,
        }
    }

    /// A token with payload.
    pub fn with_data(kind: TokenKind, data: &str, start_pos: i32, end_pos: i32) -> Self {
        Token {
            kind,
            data: Some(data.to_string()),
            start_pos,
            end_pos,
        }
    }

    /// Spring: `Token#stringValue`.
    pub fn string_value(&self) -> &str {
        self.data.as_deref().unwrap_or("")
    }

    /// Spring: `Token#isIdentifier`.
    pub fn is_identifier(&self) -> bool {
        self.kind == TokenKind::IDENTIFIER
    }

    /// Spring: `Token#isNumericRelationalOperator`.
    pub fn is_numeric_relational_operator(&self) -> bool {
        use TokenKind::*;
        matches!(self.kind, GT | GE | LT | LE | EQ | NE)
    }

    pub(crate) fn as_kind(&self, kind: TokenKind) -> Token {
        Token {
            kind,
            data: self.data.clone(),
            start_pos: self.start_pos,
            end_pos: self.end_pos,
        }
    }
}

impl fmt::Display for Token {
    /// Spring: `Token#toString` — `[NOT(!)](0,3)` or `[LITERAL_STRING:abc](0,3)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}", self.kind)?;
        if self.kind.has_payload() {
            write!(f, ":{}", self.string_value())?;
        }
        write!(f, "]({},{})", self.start_pos, self.end_pos)
    }
}

/// Spring: `Tokenizer`.
pub struct Tokenizer<'a> {
    expression: &'a str,
    chars: Vec<char>,
    pos: usize,
    max: usize,
    tokens: Vec<Token>,
}

fn is_alphabetic(c: char) -> bool {
    c.is_alphabetic()
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

impl<'a> Tokenizer<'a> {
    /// Prepares to tokenize `input`.
    pub fn new(input: &'a str) -> Self {
        let mut chars: Vec<char> = input.chars().collect();
        chars.push('\0');
        let max = chars.len();
        Tokenizer {
            expression: input,
            chars,
            pos: 0,
            max,
            tokens: Vec::new(),
        }
    }

    fn ch(&self, i: usize) -> char {
        self.chars.get(i).copied().unwrap_or('\0')
    }

    fn err(&self, pos: usize, msg: SpelMessage, inserts: Vec<Insert>) -> ExpressionException {
        ExpressionException::parse(self.expression, pos as i32, msg, inserts)
    }

    /// Spring: `Tokenizer#process`.
    pub fn process(mut self) -> SpelResult<Vec<Token>> {
        use TokenKind::*;
        while self.pos < self.max {
            let ch = self.ch(self.pos);
            if is_alphabetic(ch) {
                self.lex_identifier();
                continue;
            }
            match ch {
                '+' => self.one_or_two('+', INC, PLUS),
                '_' => self.lex_identifier(),
                '-' => self.one_or_two('-', DEC, MINUS),
                ':' => self.push_char(COLON),
                '.' => self.push_char(DOT),
                ',' => self.push_char(COMMA),
                '*' => self.push_char(STAR),
                '/' => self.push_char(DIV),
                '%' => self.push_char(MOD),
                '(' => self.push_char(LPAREN),
                ')' => self.push_char(RPAREN),
                '[' => self.push_char(LSQUARE),
                '#' => self.push_char(HASH),
                ']' => self.push_char(RSQUARE),
                '{' => self.push_char(LCURLY),
                '}' => self.push_char(RCURLY),
                '@' => self.push_char(BEAN_REF),
                '^' => self.one_or_two('[', SELECT_FIRST, POWER),
                '!' => {
                    if self.ch(self.pos + 1) == '=' {
                        self.push_pair(NE)
                    } else if self.ch(self.pos + 1) == '[' {
                        self.push_pair(PROJECT)
                    } else {
                        self.push_char(NOT)
                    }
                }
                '=' => self.one_or_two('=', EQ, ASSIGN),
                '&' => self.one_or_two('&', SYMBOLIC_AND, FACTORY_BEAN_REF),
                '|' => {
                    if self.ch(self.pos + 1) != '|' {
                        return Err(self.err(
                            self.pos,
                            SpelMessage::MISSING_CHARACTER,
                            vec!["|".into()],
                        ));
                    }
                    self.push_pair(SYMBOLIC_OR)
                }
                '?' => match self.ch(self.pos + 1) {
                    '[' => self.push_pair(SELECT),
                    ':' => self.push_pair(ELVIS),
                    '.' => self.push_pair(SAFE_NAVI),
                    _ => self.push_char(QMARK),
                },
                '$' => {
                    if self.ch(self.pos + 1) == '[' {
                        self.push_pair(SELECT_LAST)
                    } else {
                        self.lex_identifier()
                    }
                }
                '>' => self.one_or_two('=', GE, GT),
                '<' => self.one_or_two('=', LE, LT),
                '0'..='9' => self.lex_numeric_literal(ch == '0')?,
                ' ' | '\t' | '\r' | '\n' => self.pos += 1,
                '\'' => self.lex_quoted('\'', SpelMessage::NON_TERMINATING_QUOTED_STRING)?,
                '"' => self.lex_quoted('"', SpelMessage::NON_TERMINATING_DOUBLE_QUOTED_STRING)?,
                '\0' => self.pos += 1,
                '\\' => {
                    return Err(self.err(self.pos, SpelMessage::UNEXPECTED_ESCAPE_CHAR, vec![]));
                }
                other => {
                    let code = other as u32;
                    let code = if code > 0xFFFF { 0xFFFD } else { code };
                    return Err(self.err(
                        self.pos + 1,
                        SpelMessage::UNSUPPORTED_CHARACTER,
                        vec![Insert::Char(other), Insert::Int(i64::from(code))],
                    ));
                }
            }
        }
        Ok(self.tokens)
    }

    fn one_or_two(&mut self, second: char, two: TokenKind, one: TokenKind) {
        if self.ch(self.pos + 1) == second {
            self.push_pair(two);
        } else {
            self.push_char(one);
        }
    }

    fn push_char(&mut self, kind: TokenKind) {
        self.tokens
            .push(Token::new(kind, self.pos as i32, self.pos as i32 + 1));
        self.pos += 1;
    }

    fn push_pair(&mut self, kind: TokenKind) {
        self.tokens
            .push(Token::new(kind, self.pos as i32, self.pos as i32 + 2));
        self.pos += 2;
    }

    fn sub(&self, start: usize, end: usize) -> String {
        self.chars[start..end.min(self.chars.len())]
            .iter()
            .collect()
    }

    fn is_exhausted(&self) -> bool {
        self.pos >= self.max - 1
    }

    fn lex_quoted(&mut self, quote: char, msg: SpelMessage) -> SpelResult<()> {
        let start = self.pos;
        loop {
            self.pos += 1;
            let ch = self.ch(self.pos);
            let mut terminated = false;
            if ch == quote {
                if self.ch(self.pos + 1) == quote {
                    self.pos += 1;
                } else {
                    terminated = true;
                }
            }
            if self.is_exhausted() {
                return Err(self.err(start, msg, vec![]));
            }
            if terminated {
                break;
            }
        }
        self.pos += 1;
        let text = self.sub(start, self.pos);
        self.tokens.push(Token::with_data(
            TokenKind::LITERAL_STRING,
            &text,
            start as i32,
            self.pos as i32,
        ));
        Ok(())
    }

    fn lex_numeric_literal(&mut self, first_is_zero: bool) -> SpelResult<()> {
        let start = self.pos;
        let ch = self.ch(self.pos + 1);
        let is_hex_prefix = ch == 'x' || ch == 'X';
        if first_is_zero && is_hex_prefix {
            self.pos += 1;
            loop {
                self.pos += 1;
                if !is_hex(self.ch(self.pos)) {
                    break;
                }
            }
            let data = self.sub(start + 2, self.pos);
            if matches!(self.ch(self.pos), 'L' | 'l') {
                self.push_hex(&data, true, start, self.pos)?;
                self.pos += 1;
            } else {
                self.push_hex(&data, false, start, self.pos)?;
            }
            return Ok(());
        }
        loop {
            self.pos += 1;
            if !is_digit(self.ch(self.pos)) {
                break;
            }
        }
        let mut is_real = false;
        if self.ch(self.pos) == '.' {
            is_real = true;
            let dotpos = self.pos;
            loop {
                self.pos += 1;
                if !is_digit(self.ch(self.pos)) {
                    break;
                }
            }
            if self.pos == dotpos + 1 {
                self.pos = dotpos;
                let data = self.sub(start, self.pos);
                self.push_int(&data, false, start, self.pos);
                return Ok(());
            }
        }
        let mut end = self.pos;
        let c = self.ch(self.pos);
        if c == 'L' || c == 'l' {
            if is_real {
                return Err(self.err(start, SpelMessage::REAL_CANNOT_BE_LONG, vec![]));
            }
            let data = self.sub(start, end);
            self.push_int(&data, true, start, end);
            self.pos += 1;
        } else if c == 'e' || c == 'E' {
            self.pos += 1;
            if matches!(self.ch(self.pos), '+' | '-') {
                self.pos += 1;
            }
            loop {
                self.pos += 1;
                if !is_digit(self.ch(self.pos)) {
                    break;
                }
            }
            let mut is_float = false;
            if matches!(self.ch(self.pos), 'f' | 'F') {
                is_float = true;
                self.pos += 1;
            } else if matches!(self.ch(self.pos), 'd' | 'D') {
                self.pos += 1;
            }
            let data = self.sub(start, self.pos);
            self.push_real(&data, is_float, start, self.pos);
        } else {
            let mut is_float = false;
            if c == 'f' || c == 'F' {
                is_real = true;
                is_float = true;
                self.pos += 1;
                end = self.pos;
            } else if c == 'd' || c == 'D' {
                is_real = true;
                self.pos += 1;
                end = self.pos;
            }
            let data = self.sub(start, end);
            if is_real {
                self.push_real(&data, is_float, start, end);
            } else {
                self.push_int(&data, false, start, end);
            }
        }
        Ok(())
    }

    fn push_int(&mut self, data: &str, is_long: bool, start: usize, end: usize) {
        let kind = if is_long {
            TokenKind::LITERAL_LONG
        } else {
            TokenKind::LITERAL_INT
        };
        self.tokens
            .push(Token::with_data(kind, data, start as i32, end as i32));
    }

    fn push_hex(&mut self, data: &str, is_long: bool, start: usize, end: usize) -> SpelResult<()> {
        if data.is_empty() {
            return Err(if is_long {
                let text = self.sub(start, end + 1);
                self.err(start, SpelMessage::NOT_A_LONG, vec![text.into()])
            } else {
                let text = self.sub(start, end);
                self.err(start, SpelMessage::NOT_AN_INTEGER, vec![text.into()])
            });
        }
        let kind = if is_long {
            TokenKind::LITERAL_HEXLONG
        } else {
            TokenKind::LITERAL_HEXINT
        };
        self.tokens
            .push(Token::with_data(kind, data, start as i32, end as i32));
        Ok(())
    }

    fn push_real(&mut self, data: &str, is_float: bool, start: usize, end: usize) {
        let kind = if is_float {
            TokenKind::LITERAL_REAL_FLOAT
        } else {
            TokenKind::LITERAL_REAL
        };
        self.tokens
            .push(Token::with_data(kind, data, start as i32, end as i32));
    }

    fn lex_identifier(&mut self) {
        let start = self.pos;
        loop {
            self.pos += 1;
            let c = self.ch(self.pos);
            if !(is_alphabetic(c) || is_digit(c) || c == '_' || c == '$') {
                break;
            }
        }
        let text = self.sub(start, self.pos);
        let n = text.chars().count();
        if n == 2 || n == 3 {
            if let Some(kind) = TokenKind::alternative(&text.to_ascii_uppercase()) {
                self.tokens.push(Token::with_data(
                    kind,
                    &text,
                    start as i32,
                    (start + kind.len()) as i32,
                ));
                return;
            }
        }
        self.tokens.push(Token::with_data(
            TokenKind::IDENTIFIER,
            &text,
            start as i32,
            self.pos as i32,
        ));
    }
}
