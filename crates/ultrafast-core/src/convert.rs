//! Type conversion. Spring: `org.springframework.core.convert`.
//!
//! Converters are registered per `(source TypeKey, target TypeKey)` pair and operate on
//! type-erased values, so callers that only know types at runtime (property binding, `@Value`
//! injection, web argument resolution) can use the same service as typed callers.

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use crate::{BoxError, TypeKey};

/// Value produced by a converter.
pub type Converted = Box<dyn Any + Send + Sync>;

/// Type-erased converter function: `Ok(None)` stands for Spring's `null` result
/// (e.g. converting `""` to a number).
pub type ConverterFn = Arc<
    dyn Fn(&dyn Any, &dyn ConversionService) -> Result<Option<Converted>, BoxError> + Send + Sync,
>;

/// Conversion failures, named after the Spring exceptions.
#[derive(Debug, thiserror::Error)]
pub enum ConversionError {
    /// Spring: `org.springframework.core.convert.ConverterNotFoundException`.
    #[error(
        "ConverterNotFoundException: No converter found capable of converting from type [{source_type}] to type [{target_type}]"
    )]
    ConverterNotFound {
        /// Source type name.
        source_type: &'static str,
        /// Target type name.
        target_type: &'static str,
    },
    /// Spring: `org.springframework.core.convert.ConversionFailedException`.
    #[error(
        "ConversionFailedException: Failed to convert from type [{source_type}] to type [{target_type}] for value [{value}]: {cause}"
    )]
    ConversionFailed {
        /// Source type name.
        source_type: &'static str,
        /// Target type name.
        target_type: &'static str,
        /// Debug rendering of the source value when it is a string or number, else `?`.
        value: String,
        /// Underlying error.
        cause: BoxError,
    },
}

/// Spring: `org.springframework.core.convert.ConversionService`.
pub trait ConversionService: Send + Sync {
    /// Spring: `ConversionService#canConvert(Class, Class)`.
    fn can_convert(&self, source: TypeKey, target: TypeKey) -> bool;

    /// Spring: `ConversionService#convert(Object, TypeDescriptor, TypeDescriptor)` on erased values.
    fn convert_any(
        &self,
        source: &dyn Any,
        source_type: TypeKey,
        target: TypeKey,
    ) -> Result<Option<Converted>, ConversionError>;
}

impl dyn ConversionService + '_ {
    /// Typed conversion. Spring: `ConversionService#convert(Object, Class)`.
    pub fn convert<S: Any, T: Any>(&self, source: &S) -> Result<Option<T>, ConversionError> {
        typed(self, source)
    }
}

fn typed<S: Any, T: Any>(
    cs: &(impl ConversionService + ?Sized),
    source: &S,
) -> Result<Option<T>, ConversionError> {
    let out = cs.convert_any(source, TypeKey::of::<S>(), TypeKey::of::<T>())?;
    Ok(out.map(|b| {
        *b.downcast::<T>()
            .expect("converter returned the declared target type")
    }))
}

fn render(value: &dyn Any) -> String {
    if let Some(s) = value.downcast_ref::<String>() {
        return s.clone();
    }
    if let Some(s) = value.downcast_ref::<&'static str>() {
        return (*s).to_string();
    }
    macro_rules! try_render { ($($t:ty),*) => { $( if let Some(v) = value.downcast_ref::<$t>() { return v.to_string(); } )* } }
    try_render!(
        i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64, bool, char
    );
    "?".to_string()
}

/// Spring: `org.springframework.core.convert.support.GenericConversionService` +
/// `DefaultConversionService` (the default converters are installed by [`DefaultConversionService::new`]).
pub struct DefaultConversionService {
    converters: RwLock<HashMap<(TypeKey, TypeKey), ConverterFn>>,
}

impl Default for DefaultConversionService {
    fn default() -> Self {
        Self::new()
    }
}

impl DefaultConversionService {
    /// A service with no converters. Spring: `new GenericConversionService()`.
    pub fn empty() -> Self {
        DefaultConversionService {
            converters: RwLock::new(HashMap::new()),
        }
    }

    /// A service with the default converters (strings, numbers, booleans, chars, durations).
    /// Spring: `new DefaultConversionService()`.
    pub fn new() -> Self {
        let s = Self::empty();
        add_default_converters(&s);
        s
    }

    /// Shared default instance. Spring: `DefaultConversionService.getSharedInstance()`.
    pub fn shared_instance() -> &'static DefaultConversionService {
        static SHARED: std::sync::OnceLock<DefaultConversionService> = std::sync::OnceLock::new();
        SHARED.get_or_init(DefaultConversionService::new)
    }

    /// Registers an erased converter. Spring: `ConverterRegistry#addConverter(GenericConverter)`.
    pub fn add_converter_fn(&self, source: TypeKey, target: TypeKey, f: ConverterFn) {
        self.converters
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert((source, target), f);
    }

    /// Registers a typed converter. Spring: `ConverterRegistry#addConverter(Converter)`.
    pub fn add_converter<S, T, F>(&self, f: F)
    where
        S: Any,
        T: Any + Send + Sync,
        F: Fn(&S) -> Result<T, BoxError> + Send + Sync + 'static,
    {
        self.add_optional_converter::<S, T, _>(move |s| f(s).map(Some));
    }

    /// Registers a typed converter that may produce `None` (Spring: a converter returning `null`).
    pub fn add_optional_converter<S, T, F>(&self, f: F)
    where
        S: Any,
        T: Any + Send + Sync,
        F: Fn(&S) -> Result<Option<T>, BoxError> + Send + Sync + 'static,
    {
        self.add_converter_fn(
            TypeKey::of::<S>(),
            TypeKey::of::<T>(),
            Arc::new(move |any, _| {
                let s = any
                    .downcast_ref::<S>()
                    .expect("source type matches converter key");
                Ok(f(s)?.map(|t| Box::new(t) as Converted))
            }),
        );
    }

    /// Registers string <-> enum and integer (ordinal) <-> enum converters for an enum, given
    /// its constants in declaration order. Spring: `StringToEnumConverterFactory`,
    /// `EnumToStringConverter`, `IntegerToEnumConverterFactory`, `EnumToIntegerConverter`.
    pub fn add_enum<E>(&self, constants: &[(&'static str, E)])
    where
        E: Any + Clone + PartialEq + Send + Sync,
    {
        let values: Arc<Vec<(&'static str, E)>> = Arc::new(constants.to_vec());
        let v = values.clone();
        self.add_optional_converter::<String, E, _>(move |s| {
            let s = s.trim();
            if s.is_empty() {
                return Ok(None);
            }
            v.iter()
                .find(|(n, _)| *n == s)
                .map(|(_, e)| Some(e.clone()))
                .ok_or_else(|| {
                    format!("No enum constant {}.{s}", std::any::type_name::<E>()).into()
                })
        });
        let v = values.clone();
        self.add_converter::<E, String, _>(move |e| {
            v.iter()
                .find(|(_, x)| x == e)
                .map(|(n, _)| n.to_string())
                .ok_or_else(|| "unknown enum constant".into())
        });
        let v = values.clone();
        self.add_converter::<i32, E, _>(move |i| {
            usize::try_from(*i)
                .ok()
                .and_then(|i| v.get(i))
                .map(|(_, e)| e.clone())
                .ok_or_else(|| format!("No enum constant with ordinal {i}").into())
        });
        let v = values;
        self.add_converter::<E, i32, _>(move |e| {
            v.iter()
                .position(|(_, x)| x == e)
                .map(|p| p as i32)
                .ok_or_else(|| "unknown enum constant".into())
        });
    }

    /// Spring: `ConverterRegistry#removeConvertible`.
    pub fn remove_convertible(&self, source: TypeKey, target: TypeKey) {
        self.converters
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(source, target));
    }

    /// Typed conversion. Spring: `ConversionService#convert(Object, Class)`.
    pub fn convert<S: Any, T: Any>(&self, source: &S) -> Result<Option<T>, ConversionError> {
        typed(self, source)
    }

    /// Converts a string. Convenience for `convert::<String, T>`.
    pub fn convert_str<T: Any>(&self, source: &str) -> Result<Option<T>, ConversionError> {
        typed(self, &source.to_string())
    }

    /// Spring: `StringToCollectionConverter`/`StringToArrayConverter`: comma-delimited, trimmed,
    /// element-converted; `""` gives an empty list.
    pub fn convert_str_to_vec<T: Any>(&self, source: &str) -> Result<Vec<T>, ConversionError> {
        if source.trim().is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for part in source.split(',') {
            if let Some(v) = self.convert_str::<T>(part.trim())? {
                out.push(v);
            }
        }
        Ok(out)
    }

    /// Spring: `CollectionToStringConverter`/`ArrayToStringConverter`: element-converted, joined by `,`.
    pub fn convert_slice_to_string<S: Any>(&self, source: &[S]) -> Result<String, ConversionError> {
        let mut parts = Vec::with_capacity(source.len());
        for s in source {
            parts.push(self.convert::<S, String>(s)?.unwrap_or_default());
        }
        Ok(parts.join(","))
    }

    /// Spring: `CollectionToCollectionConverter`/`ArrayToArrayConverter` with element conversion.
    pub fn convert_slice<S: Any, T: Any>(&self, source: &[S]) -> Result<Vec<T>, ConversionError> {
        let mut out = Vec::with_capacity(source.len());
        for s in source {
            if let Some(t) = self.convert::<S, T>(s)? {
                out.push(t);
            }
        }
        Ok(out)
    }

    /// Spring: `CollectionToObjectConverter`: the first element, converted; empty gives `None`.
    pub fn convert_slice_to_object<S: Any, T: Any>(
        &self,
        source: &[S],
    ) -> Result<Option<T>, ConversionError> {
        match source.first() {
            Some(s) => self.convert::<S, T>(s),
            None => Ok(None),
        }
    }
}

impl ConversionService for DefaultConversionService {
    fn can_convert(&self, source: TypeKey, target: TypeKey) -> bool {
        let source = if source == TypeKey::of::<&'static str>() {
            TypeKey::of::<String>()
        } else {
            source
        };
        self.converters
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&(source, target))
    }

    fn convert_any(
        &self,
        source: &dyn Any,
        source_type: TypeKey,
        target: TypeKey,
    ) -> Result<Option<Converted>, ConversionError> {
        if let Some(s) = source.downcast_ref::<&'static str>() {
            return self.convert_any(&s.to_string(), TypeKey::of::<String>(), target);
        }
        let f = self
            .converters
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(source_type, target))
            .cloned();
        let Some(f) = f else {
            return Err(ConversionError::ConverterNotFound {
                source_type: source_type.name(),
                target_type: target.name(),
            });
        };
        f(source, self).map_err(|cause| ConversionError::ConversionFailed {
            source_type: source_type.name(),
            target_type: target.name(),
            value: render(source),
            cause,
        })
    }
}

/// Number representation used to convert between numeric types with range checks.
#[derive(Clone, Copy, Debug)]
enum Num {
    I(i128),
    U(u128),
    F(f64),
}

trait NumberLike: Sized + Copy + Any + Send + Sync + ToString {
    fn to_num(self) -> Num;
    fn from_num(n: Num) -> Option<Self>;
    fn parse(s: &str) -> Result<Self, BoxError>;
}

macro_rules! int_like {
    ($($t:ty),*) => {$(
        impl NumberLike for $t {
            #[allow(unused_comparisons)]
            fn to_num(self) -> Num {
                if self < 0 { Num::I(self as i128) } else { Num::U(self as u128) }
            }
            fn from_num(n: Num) -> Option<Self> {
                match n {
                    Num::I(i) => <$t>::try_from(i).ok(),
                    Num::U(u) => <$t>::try_from(u).ok(),
                    Num::F(f) => {
                        if !f.is_finite() { return None; }
                        let t = f.trunc();
                        if t < <$t>::MIN as f64 || t > <$t>::MAX as f64 { None } else { Some(t as $t) }
                    }
                }
            }
            fn parse(s: &str) -> Result<Self, BoxError> {
                let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
                let (neg, body) = match s.strip_prefix('-') { Some(r) => (true, r), None => (false, s.as_str()) };
                let hex = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")).or_else(|| body.strip_prefix('#'));
                let v: i128 = match hex {
                    Some(h) => i128::from_str_radix(h, 16)?,
                    None => body.parse::<i128>()?,
                };
                let v = if neg { -v } else { v };
                <$t>::try_from(v).map_err(|_| format!("Number '{s}' out of range for {}", stringify!($t)).into())
            }
        }
    )*};
}
int_like!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

macro_rules! float_like {
    ($($t:ty),*) => {$(
        impl NumberLike for $t {
            fn to_num(self) -> Num { Num::F(self as f64) }
            fn from_num(n: Num) -> Option<Self> {
                Some(match n { Num::I(i) => i as $t, Num::U(u) => u as $t, Num::F(f) => f as $t })
            }
            fn parse(s: &str) -> Result<Self, BoxError> { Ok(s.trim().parse::<$t>()?) }
        }
    )*};
}
float_like!(f32, f64);

fn add_number<S: NumberLike, T: NumberLike>(s: &DefaultConversionService) {
    s.add_converter::<S, T, _>(|v| {
        T::from_num(v.to_num()).ok_or_else(|| {
            format!(
                "Could not convert number [{}] of type [{}] to target class [{}]: overflow",
                v.to_string(),
                std::any::type_name::<S>(),
                std::any::type_name::<T>()
            )
            .into()
        })
    });
}

fn add_number_type<T: NumberLike>(s: &DefaultConversionService) {
    s.add_optional_converter::<String, T, _>(|v| {
        if v.trim().is_empty() {
            Ok(None)
        } else {
            T::parse(v).map(Some)
        }
    });
    s.add_converter::<T, String, _>(|v| Ok(format_number(*v)));
    s.add_converter::<T, char, _>(|v| {
        u32::from_num(v.to_num())
            .and_then(char::from_u32)
            .ok_or_else(|| "not a valid char code".into())
    });
    s.add_converter::<char, T, _>(|c| {
        T::from_num(Num::U(*c as u128)).ok_or_else(|| "char code out of range".into())
    });
    macro_rules! each_target { ($($t:ty),*) => { $( add_number::<T, $t>(s); )* } }
    each_target!(
        i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
    );
}

fn format_number<T: NumberLike>(v: T) -> String {
    match v.to_num() {
        // `{:?}` keeps a trailing `.0` like Java's `Float#toString`.
        Num::F(f) if TypeKey::of::<T>() == TypeKey::of::<f32>() => format!("{:?}", f as f32),
        Num::F(f) => format!("{f:?}"),
        _ => v.to_string(),
    }
}

/// Spring Boot style duration parsing: `PT10S` (ISO-8601 subset), `10s`, `500ms`, `2m`, `1h`,
/// `1d`, `100us`, `10ns`, or a bare number of milliseconds.
pub fn parse_duration(input: &str) -> Result<Duration, BoxError> {
    let s = input.trim();
    if let Some(iso) = s.strip_prefix("PT").or_else(|| s.strip_prefix("pt")) {
        let mut total = 0f64;
        let mut num = String::new();
        for c in iso.chars() {
            match c {
                '0'..='9' | '.' => num.push(c),
                'H' | 'h' | 'M' | 'm' | 'S' | 's' => {
                    let v: f64 = num.parse()?;
                    num.clear();
                    total += v * match c.to_ascii_uppercase() {
                        'H' => 3600.0,
                        'M' => 60.0,
                        _ => 1.0,
                    };
                }
                _ => return Err(format!("'{input}' is not a valid duration").into()),
            }
        }
        if !num.is_empty() {
            return Err(format!("'{input}' is not a valid duration").into());
        }
        return Ok(Duration::from_secs_f64(total));
    }
    let split = s
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(s.len());
    let (n, unit) = s.split_at(split);
    let n: u64 = n
        .parse()
        .map_err(|_| format!("'{input}' is not a valid duration"))?;
    Ok(match unit.trim().to_ascii_lowercase().as_str() {
        "" | "ms" => Duration::from_millis(n),
        "ns" => Duration::from_nanos(n),
        "us" => Duration::from_micros(n),
        "s" => Duration::from_secs(n),
        "m" => Duration::from_secs(n * 60),
        "h" => Duration::from_secs(n * 3600),
        "d" => Duration::from_secs(n * 86400),
        _ => return Err(format!("'{input}' is not a valid duration").into()),
    })
}

fn add_default_converters(s: &DefaultConversionService) {
    macro_rules! numbers { ($($t:ty),*) => { $( add_number_type::<$t>(s); )* } }
    numbers!(
        i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
    );

    s.add_converter::<String, String, _>(|v| Ok(v.clone()));
    s.add_optional_converter::<String, bool, _>(|v| {
        let t = v.trim();
        if t.is_empty() {
            return Ok(None);
        }
        match t.to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => Ok(Some(true)),
            "false" | "off" | "no" | "0" => Ok(Some(false)),
            _ => Err(format!("Invalid boolean value '{v}'").into()),
        }
    });
    s.add_converter::<bool, String, _>(|v| Ok(v.to_string()));
    s.add_optional_converter::<String, char, _>(|v| {
        let mut it = v.chars();
        match (it.next(), it.next()) {
            (None, _) => Ok(None),
            (Some(c), None) => Ok(Some(c)),
            _ => Err(format!(
                "Can only convert a [String] with length of 1 to a [Character]; string value '{v}'  has length of {}",
                v.chars().count()
            )
            .into()),
        }
    });
    s.add_converter::<char, String, _>(|v| Ok(v.to_string()));
    s.add_optional_converter::<String, Duration, _>(|v| {
        if v.trim().is_empty() {
            Ok(None)
        } else {
            parse_duration(v).map(Some)
        }
    });
    s.add_converter::<String, std::path::PathBuf, _>(|v| Ok(std::path::PathBuf::from(v)));
}
