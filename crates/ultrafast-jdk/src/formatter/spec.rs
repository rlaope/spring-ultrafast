//! Parsing Java Formatter specifications without converting format text to UTF-8.
use ultrafast_translate::runtime::{Heap, Thrown};

pub(super) const LEFT: u8 = 1;
pub(super) const ALT: u8 = 2;
pub(super) const PLUS: u8 = 4;
pub(super) const SPACE: u8 = 8;
pub(super) const ZERO: u8 = 16;
pub(super) const GROUP: u8 = 32;
pub(super) const PARENS: u8 = 64;
const RELATIVE: u8 = 128;
const FLAG_CHARS: &[u8] = b"-#+ 0,(<";

#[derive(Clone, Copy)]
pub(super) enum Argument {
    None,
    Ordinary,
    Explicit(usize),
    Previous,
}

pub(super) struct Spec {
    pub(super) conversion: char,
    pub(super) upper: bool,
    pub(super) flags: u8,
    pub(super) width: Option<usize>,
    pub(super) precision: Option<usize>,
    pub(super) argument: Argument,
}

pub(super) enum Piece<'a> {
    Literal(&'a [u16]),
    Conversion(Spec),
}

pub(super) struct Error {
    class: &'static str,
    message: Vec<u16>,
}

impl Error {
    fn ascii(class: &'static str, message: impl AsRef<str>) -> Self {
        Self {
            class,
            message: message.as_ref().encode_utf16().collect(),
        }
    }

    pub(super) fn throw(self, heap: &mut Heap) -> Thrown {
        exception_types(heap);
        let error = heap.throw(self.class);
        let message = heap.string(self.message);
        match heap.initialize_throwable(error.0, message, None) {
            Ok(()) => error,
            Err(cause) => cause,
        }
    }
}

const ILLEGAL_FLAGS: &str = "java.util.IllegalFormatFlagsException";
const ILLEGAL_PRECISION: &str = "java.util.IllegalFormatPrecisionException";
const ILLEGAL_WIDTH: &str = "java.util.IllegalFormatWidthException";
const ILLEGAL_INDEX: &str = "java.util.IllegalFormatArgumentIndexException";

pub(super) fn exception_types(heap: &mut Heap) {
    const BASE: &str = "java.util.IllegalFormatException";
    heap.set_parents(BASE, &["java.lang.IllegalArgumentException"]);
    for class in [
        ILLEGAL_FLAGS,
        ILLEGAL_PRECISION,
        ILLEGAL_WIDTH,
        ILLEGAL_INDEX,
        "java.util.DuplicateFormatFlagsException",
        "java.util.FormatFlagsConversionMismatchException",
        "java.util.IllegalFormatCodePointException",
        "java.util.IllegalFormatConversionException",
        "java.util.MissingFormatArgumentException",
        "java.util.MissingFormatWidthException",
        "java.util.UnknownFormatConversionException",
    ] {
        heap.set_parents(class, &[BASE]);
    }
}

fn flag_text(flags: u8) -> String {
    FLAG_CHARS
        .iter()
        .enumerate()
        .filter_map(|(i, &ch)| (flags & (1 << i) != 0).then_some(char::from(ch)))
        .collect()
}

impl Spec {
    pub(super) fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    fn spelling(&self) -> String {
        let mut text = format!("%{}", flag_text(self.flags));
        if let Argument::Explicit(index) = self.argument {
            text.push_str(&format!("{}$", index + 1));
        }
        if let Some(width) = self.width {
            text.push_str(&width.to_string());
        }
        if let Some(precision) = self.precision {
            text.push_str(&format!(".{precision}"));
        }
        text.push(if self.upper {
            self.conversion.to_ascii_uppercase()
        } else {
            self.conversion
        });
        text
    }

    pub(super) fn mismatch(&self, flags: u8) -> Error {
        Error::ascii(
            "java.util.FormatFlagsConversionMismatchException",
            format!(
                "Conversion = {}, Flags = {}",
                self.conversion,
                flag_text(flags),
            ),
        )
    }

    pub(super) fn missing_argument(&self) -> Error {
        Error::ascii(
            "java.util.MissingFormatArgumentException",
            format!("Format specifier '{}'", self.spelling()),
        )
    }

    pub(super) fn bad_argument(&self, class: &str) -> Error {
        Error::ascii(
            "java.util.IllegalFormatConversionException",
            format!("{} != {class}", self.conversion),
        )
    }

    pub(super) fn bad_code_point(code_point: i32) -> Error {
        Error::ascii(
            "java.util.IllegalFormatCodePointException",
            format!("Code point = 0x{code_point:x}"),
        )
    }

    fn require_width(&self, flags: u8) -> Result<(), Error> {
        if self.width.is_none() && self.has(flags) {
            Err(Error::ascii(
                "java.util.MissingFormatWidthException",
                self.spelling(),
            ))
        } else {
            Ok(())
        }
    }

    fn forbid_precision(&self) -> Result<(), Error> {
        if let Some(n) = self.precision {
            Err(Error::ascii(ILLEGAL_PRECISION, n.to_string()))
        } else {
            Ok(())
        }
    }

    fn restrict_flags(&self, allowed: u8) -> Result<(), Error> {
        let forbidden = self.flags & !(allowed | RELATIVE);
        if forbidden != 0 {
            let first = 1 << forbidden.trailing_zeros();
            Err(self.mismatch(first))
        } else {
            Ok(())
        }
    }

    fn illegal_flags(&self) -> Error {
        Error::ascii(
            ILLEGAL_FLAGS,
            format!("Flags = '{}'", flag_text(self.flags)),
        )
    }

    fn check(&self) -> Result<(), Error> {
        match self.conversion {
            's' | 'b' | 'h' => {
                if self.conversion != 's' && self.has(ALT) {
                    return Err(self.mismatch(ALT));
                }
                self.require_width(LEFT)?;
                self.restrict_flags(LEFT | ALT)
            }
            'c' => {
                self.forbid_precision()?;
                self.restrict_flags(LEFT)?;
                self.require_width(LEFT)
            }
            'd' | 'x' | 'f' => {
                self.require_width(LEFT | ZERO)?;
                if (self.has(PLUS) && self.has(SPACE)) || (self.has(LEFT) && self.has(ZERO)) {
                    return Err(self.illegal_flags());
                }
                if self.conversion != 'f' {
                    self.forbid_precision()?;
                }
                match self.conversion {
                    'd' => self.restrict_flags(!ALT),
                    'x' => self.restrict_flags(!GROUP),
                    _ => Ok(()),
                }
            }
            '%' => {
                self.forbid_precision()?;
                if self.flags & !LEFT != 0 {
                    return Err(self.illegal_flags());
                }
                self.require_width(LEFT)
            }
            'n' => {
                self.forbid_precision()?;
                if let Some(w) = self.width {
                    return Err(Error::ascii(ILLEGAL_WIDTH, w.to_string()));
                }
                if self.flags != 0 {
                    return Err(self.illegal_flags());
                }
                Ok(())
            }
            _ => unreachable!("conversion validated by parser"),
        }
    }
}

fn unknown(first: u16) -> Error {
    let mut message: Vec<u16> = "Conversion = '".encode_utf16().collect();
    message.extend([first, u16::from(b'\'')]);
    Error {
        class: "java.util.UnknownFormatConversionException",
        message,
    }
}

fn digits(input: &[u16], cursor: &mut usize) -> Option<Option<usize>> {
    let start = *cursor;
    let mut result = Some(0_usize);
    while let Some(&digit @ 48..=57) = input.get(*cursor) {
        *cursor += 1;
        result = result
            .and_then(|n| n.checked_mul(10)?.checked_add(usize::from(digit - 48)))
            .filter(|&n| n <= i32::MAX as usize);
    }
    (*cursor != start).then_some(result)
}

pub(super) fn parse(input: &[u16]) -> Result<Vec<Piece<'_>>, Error> {
    let mut pieces = Vec::new();
    let mut cursor = 0;
    while let Some(offset) = input[cursor..].iter().position(|&c| c == u16::from(b'%')) {
        if offset > 0 {
            pieces.push(Piece::Literal(&input[cursor..cursor + offset]));
        }
        cursor += offset + 1;
        let start = cursor;
        let explicit =
            digits(input, &mut cursor).filter(|_| input.get(cursor) == Some(&u16::from(b'$')));
        if explicit.is_some() {
            cursor += 1;
        } else {
            cursor = start;
        }
        let mut flags = 0;
        let mut duplicate = None;
        while let Some(&unit) = input.get(cursor) {
            let Some(i) = FLAG_CHARS.iter().position(|&ch| u16::from(ch) == unit) else {
                break;
            };
            let bit = 1 << i;
            if flags & bit != 0 && duplicate.is_none() {
                duplicate = Some(char::from(FLAG_CHARS[i]));
            }
            flags |= bit;
            cursor += 1;
        }
        let width = digits(input, &mut cursor);
        let first = input.get(start).copied().unwrap_or(u16::from(b'%'));
        let precision = if input.get(cursor) == Some(&u16::from(b'.')) {
            cursor += 1;
            Some(digits(input, &mut cursor).ok_or_else(|| unknown(first))?)
        } else {
            None
        };
        let raw = input.get(cursor).copied().ok_or_else(|| unknown(first))?;
        let conv = u8::try_from(raw)
            .ok()
            .filter(|b| b.is_ascii_alphabetic() || *b == b'%')
            .ok_or_else(|| unknown(first))?;
        cursor += 1;
        let mut argument = match explicit {
            Some(Some(index)) if index > 0 => Argument::Explicit(index - 1),
            Some(Some(_)) => {
                return Err(Error::ascii(
                    ILLEGAL_INDEX,
                    "Illegal format argument index = 0",
                ));
            }
            Some(None) => {
                return Err(Error::ascii(
                    ILLEGAL_INDEX,
                    "Format argument index: (not representable as int)",
                ));
            }
            None => Argument::Ordinary,
        };
        if let Some(flag) = duplicate {
            return Err(Error::ascii(
                "java.util.DuplicateFormatFlagsException",
                format!("Flags = '{flag}'"),
            ));
        }
        let width = width
            .map(|n| n.ok_or_else(|| Error::ascii(ILLEGAL_WIDTH, i32::MIN.to_string())))
            .transpose()?;
        let precision = precision
            .map(|n| n.ok_or_else(|| Error::ascii(ILLEGAL_PRECISION, i32::MIN.to_string())))
            .transpose()?;
        if !b"sSbBhHcCdxXf%n".contains(&conv) {
            return Err(unknown(raw));
        }
        if matches!(conv, b'%' | b'n') {
            argument = Argument::None;
        } else if flags & RELATIVE != 0 {
            argument = Argument::Previous;
        }
        let spec = Spec {
            conversion: char::from(conv.to_ascii_lowercase()),
            upper: conv.is_ascii_uppercase(),
            flags,
            width,
            precision,
            argument,
        };
        spec.check()?;
        pieces.push(Piece::Conversion(spec));
    }
    if cursor < input.len() {
        pieces.push(Piece::Literal(&input[cursor..]));
    }
    Ok(pieces)
}
