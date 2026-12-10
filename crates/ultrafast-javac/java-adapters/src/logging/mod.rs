//! SLF4J 2.x on a bounded Logback console configuration.
mod config;

use std::{collections::BTreeMap, io::Write};
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub use config::preflight;
use config::{Plan, Token};

const LOGGER: &str = "org.slf4j.Logger";
const FACTORY: &str = "org.slf4j.LoggerFactory";
const LOGBACK_LOGGER: &str = "ch.qos.logback.classic.Logger";
const LEVEL: &str = "ch.qos.logback.classic.Level";
const CONTEXT: &str = "ch.qos.logback.classic.LoggerContext";
const CONTEXT_SLOT: &str = "$ultrafast.LogbackLoggerContext";
const ROOT: &[u16] = &[82, 79, 79, 84];
const DOT: u16 = b'.' as u16;
const DOLLAR: u16 = b'$' as u16;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    All,
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Off,
}

impl Level {
    fn parse(name: &str) -> Option<Self> {
        [
            Self::All,
            Self::Trace,
            Self::Debug,
            Self::Info,
            Self::Warn,
            Self::Error,
            Self::Off,
        ]
        .into_iter()
        .find(|level| name.eq_ignore_ascii_case(level.name()))
    }

    fn name(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
            Self::Off => "OFF",
        }
    }
}

struct Logger {
    name: Value,
    parent: Option<Value>,
    explicit: Option<Level>,
}

struct Context {
    plan: Plan,
    root: Value,
    loggers: BTreeMap<Vec<u16>, Value>,
}

pub fn logger_type(heap: &mut Heap) {
    heap.set_parents(LOGGER, &["java.lang.Object"]);
    logback_logger_type(heap);
}

pub fn logback_logger_type(heap: &mut Heap) {
    heap.set_parents(
        LOGBACK_LOGGER,
        &["java.lang.Object", LOGGER, "java.io.Serializable"],
    );
}

pub fn logger_factory_type(heap: &mut Heap) {
    heap.set_parents(FACTORY, &["java.lang.Object"]);
    logger_type(heap);
}

pub fn level_type(heap: &mut Heap) {
    heap.set_parents(LEVEL, &["java.lang.Object", "java.io.Serializable"]);
}

fn context(heap: &mut Heap) -> JavaResult {
    if let Ok(instance) = heap.get_static(CONTEXT_SLOT) {
        return Ok(instance);
    }
    let Some(metadata) = heap.app_metadata() else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let plan = config::plan(metadata).map_err(|(_, reason)| {
        heap.throw_with_message("java.lang.IllegalStateException", reason)
    })?;
    let root_name = heap.intern(ROOT);
    let root = new_logger(heap, root_name, None, Some(plan.root))?;
    let instance = heap.object(CONTEXT, &[]);
    heap.set_native_traced(
        instance,
        Context {
            plan,
            root,
            loggers: BTreeMap::new(),
        },
        |state, visit| {
            visit(state.root);
            state.loggers.values().copied().for_each(visit);
        },
    )?;
    heap.set_static(CONTEXT_SLOT, instance);
    Ok(instance)
}

fn new_logger(
    heap: &mut Heap,
    name: Value,
    parent: Option<Value>,
    explicit: Option<Level>,
) -> JavaResult {
    let logger = heap.object(LOGBACK_LOGGER, &[]);
    heap.set_native_traced(
        logger,
        Logger {
            name,
            parent,
            explicit,
        },
        |state, visit| {
            visit(state.name);
            state.parent.into_iter().for_each(visit);
        },
    )?;
    Ok(logger)
}

fn lookup(heap: &mut Heap, name: &[u16], name_value: Value) -> JavaResult {
    let context = context(heap)?;
    if let Some(logger) = heap.native_mut::<Context>(context)?.loggers.get(name) {
        return Ok(*logger);
    }
    let mut parent = heap.native_mut::<Context>(context)?.root;
    let parts = name
        .iter()
        .enumerate()
        .filter(|(_, part)| matches!(**part, DOT | DOLLAR))
        .map(|(index, _)| index)
        .chain(std::iter::once(name.len()));
    for end in parts {
        let key = &name[..end];
        let cached = heap
            .native_mut::<Context>(context)?
            .loggers
            .get(key)
            .copied();
        parent = if let Some(logger) = cached {
            logger
        } else {
            let label = if end == name.len() {
                name_value
            } else {
                heap.string(key.to_vec())
            };
            let logger = new_logger(heap, label, Some(parent), None)?;
            heap.native_mut::<Context>(context)?
                .loggers
                .insert(key.to_vec(), logger);
            logger
        };
    }
    Ok(parent)
}

pub fn get_logger_name(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [name_value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if name_value == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "name argument cannot be null",
        ));
    }
    let Some(name) = heap.string_units(name_value).map(<[u16]>::to_vec) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if name.len() == ROOT.len()
        && name
            .iter()
            .zip(ROOT)
            .all(|(&actual, &root)| actual == root || actual == root + 32)
    {
        let context = context(heap)?;
        return Ok(heap.native_mut::<Context>(context)?.root);
    }
    lookup(heap, &name, name_value)
}

pub fn get_logger_class(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [class] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = heap.class_name(class, false)?;
    get_logger_name(heap, &[name])
}

pub fn name(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Logger>(receiver)?.name)
}

fn level_object(heap: &mut Heap, level: Level) -> JavaResult {
    let key = format!("{LEVEL}#{}", level.name());
    if let Ok(value) = heap.get_static(&key) {
        return Ok(value);
    }
    level_type(heap);
    let value = heap.object(LEVEL, &[]);
    // The log level is a fieldless enum.
    heap.set_native_leaf(value, level)?;
    heap.set_static(&key, value);
    Ok(value)
}

pub fn debug_level(heap: &mut Heap) -> JavaResult {
    level_object(heap, Level::Debug)
}
pub fn info_level(heap: &mut Heap) -> JavaResult {
    level_object(heap, Level::Info)
}
pub fn warn_level(heap: &mut Heap) -> JavaResult {
    level_object(heap, Level::Warn)
}

pub fn level(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    match heap.native_mut::<Logger>(receiver)?.explicit {
        Some(level) => level_object(heap, level),
        None => Ok(Value::Null),
    }
}

pub fn set_level(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let level = if value == Value::Null {
        None
    } else {
        Some(*heap.native_mut::<Level>(value)?)
    };
    let logger = heap.native_mut::<Logger>(receiver)?;
    if logger.parent.is_none() && level.is_none() {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "The level of the root logger cannot be set to null",
        ));
    }
    logger.explicit = level;
    Ok(Value::Void)
}

fn effective(heap: &mut Heap, mut receiver: Value) -> JavaResult<Level> {
    loop {
        let logger = heap.native_mut::<Logger>(receiver)?;
        if let Some(level) = logger.explicit {
            return Ok(level);
        }
        let Some(parent) = logger.parent else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        receiver = parent;
    }
}

pub fn effective_level(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let level = effective(heap, receiver)?;
    level_object(heap, level)
}

fn text(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|ch| ch.unwrap_or('?'))
        .collect()
}

fn log(heap: &mut Heap, receiver: Value, args: &[Value], level: Level) -> JavaResult {
    if effective(heap, receiver)? > level {
        return Ok(Value::Void);
    }
    let [message] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let message = if message == Value::Null {
        "null".to_owned()
    } else {
        let Some(units) = heap.string_units(message) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        text(units)
    };
    let name = heap.native_mut::<Logger>(receiver)?.name;
    let Some(units) = heap.string_units(name) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = text(units);
    let context = context(heap)?;
    let mut output = String::new();
    for token in &heap.native_mut::<Context>(context)?.plan.tokens {
        output.push_str(match token {
            Token::Level => level.name(),
            Token::Logger => &name,
            Token::Message => &message,
            Token::Newline => {
                if cfg!(windows) {
                    "\r\n"
                } else {
                    "\n"
                }
            }
            Token::Literal(literal) => literal,
        });
    }
    let mut writer = std::io::stdout().lock();
    writer
        .write_all(output.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|error| {
            heap.throw_with_message("java.lang.RuntimeException", &error.to_string())
        })?;
    Ok(Value::Void)
}

macro_rules! operation {
    ($log:ident, $enabled:ident, $level:ident) => {
        pub fn $log(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
            log(heap, receiver, args, Level::$level)
        }
        pub fn $enabled(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
            Ok(Value::Boolean(effective(heap, receiver)? <= Level::$level))
        }
    };
}

operation!(trace, trace_enabled, Trace);
operation!(debug, debug_enabled, Debug);
operation!(info, info_enabled, Info);
operation!(warn, warn_enabled, Warn);
operation!(error, error_enabled, Error);
