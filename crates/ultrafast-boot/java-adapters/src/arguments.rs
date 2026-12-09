//! Named values resolved by Spring MVC before entering the Java heap.
use ultrafast_boot::web::mvc::{HandlerError, Invocation, MvcError, args};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, Heap, JavaResult, MemberId, Origin,
    ParameterMetadata, Value,
};

const QUERY: &str = "org.springframework.web.bind.annotation.RequestParam";
const PATH: &str = "org.springframework.web.bind.annotation.PathVariable";
const NO_DEFAULT: &str = "\n\t\t\n\t\t\n\u{e000}\u{e001}\u{e002}\n\t\t\t\t\n";

#[derive(Clone, Copy)]
enum Type {
    Text,
    Int,
    BoxedInt,
    Long,
    Boolean,
    FromString(MemberId<'static>),
}

#[derive(Clone, Copy)]
pub(super) struct Argument {
    name: &'static str,
    query: bool,
    required: bool,
    default: Option<&'static str>,
    ty: Type,
}

pub(super) enum Resolved {
    Text(String),
    BoxedInt(i32),
    FromString(MemberId<'static>, String),
    Value(Value),
}
impl Resolved {
    pub fn in_heap(self, heap: &mut Heap) -> JavaResult {
        match self {
            Self::Text(s) => Ok(heap.string(s.encode_utf16().collect())),
            Self::BoxedInt(value) => heap.box_primitive(Value::Int(value)),
            Self::FromString(member, text) => {
                let value = heap.string(text.encode_utf16().collect());
                heap.app_construct(member.class, member.descriptor, &[value])
            }
            Self::Value(value) => Ok(value),
        }
    }
}

fn java_whitespace(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | '\u{1c}'..='\u{20}' | '\u{1680}' | '\u{2000}'..='\u{2006}'
        | '\u{2008}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{205f}' | '\u{3000}')
}

pub(super) fn java_number(raw: &str) -> Option<i64> {
    let text: String = raw.chars().filter(|&c| !java_whitespace(c)).collect();
    let (negative, unsigned) = text
        .strip_prefix('-')
        .map_or((false, text.as_str()), |s| (true, s));
    if let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
        .or_else(|| unsigned.strip_prefix('#'))
    {
        if hex.starts_with(['+', '-']) {
            return None;
        }
        let value = i128::from_str_radix(hex, 16).ok()?;
        i64::try_from(if negative { -value } else { value }).ok()
    } else {
        text.parse().ok()
    }
}

impl Argument {
    pub fn plan(
        metadata: &AppMetadata,
        parameter: &'static ParameterMetadata,
        handler: &AnnotationSite,
    ) -> Result<(Self, &'static AnnotationSite), String> {
        let at = super::servlet::at;
        let path = super::beans::site(parameter.annotations, PATH);
        let query = super::beans::site(parameter.annotations, QUERY);
        let (site, query) = match (path, query) {
            (Some(path), None) => (path, false),
            (None, Some(query)) => (query, true),
            _ => {
                return Err(at(
                    handler,
                    "translated handler argument needs one @PathVariable or @RequestParam",
                ));
            }
        };
        let ty = match parameter.descriptor {
            "Ljava/lang/String;" => Type::Text,
            "I" => Type::Int,
            "Ljava/lang/Integer;" => Type::BoxedInt,
            "J" => Type::Long,
            "Z" => Type::Boolean,
            descriptor => {
                let class = descriptor
                    .strip_prefix('L')
                    .and_then(|desc| desc.strip_suffix(';'))
                    .map(|desc| desc.replace('/', "."));
                let constructor = class
                    .as_deref()
                    .and_then(|binary| {
                        metadata.classes.iter().find(|class| {
                            class.binary_name == binary
                                && matches!(class.origin, Origin::Source { .. })
                                && class.enclosing.is_none()
                                && class.modifiers & (0x0200 | 0x0400) == 0
                        })
                    })
                    .filter(|class| {
                        !class.methods.iter().any(|method| {
                            matches!(method.id.name, "valueOf" | "of" | "from")
                                && method.modifiers & 0x0008 != 0
                                && method.parameters.len() == 1
                                && method.parameters[0].descriptor == "Ljava/lang/String;"
                        })
                    })
                    .and_then(|class| {
                        class.methods.iter().find(|method| {
                            method.id.name == "<init>"
                                && method.id.descriptor == "(Ljava/lang/String;)V"
                                && method.modifiers & 0x0001 != 0
                        })
                    });
                Type::FromString(
                    constructor
                        .ok_or_else(|| at(site, "unsupported translated MVC argument type"))?
                        .id,
                )
            }
        };
        let mut name = None;
        let mut required = true;
        let mut default = None;
        for (key, value) in site.arguments {
            match (*key, value) {
                ("name" | "value", AnnotationValue::Constant("STRING", s)) => {
                    if !s.is_empty() {
                        if name.is_some_and(|prior| prior != *s) {
                            return Err(at(
                                site,
                                "conflicting aliases for translated MVC argument name",
                            ));
                        }
                        name = Some(*s);
                    }
                }
                ("required", AnnotationValue::Constant("BOOLEAN", value)) => {
                    required = *value == "true"
                }
                ("defaultValue", AnnotationValue::Constant("STRING", NO_DEFAULT)) if query => {}
                ("defaultValue", AnnotationValue::Constant("STRING", value))
                    if query && !value.contains(['$', '#']) =>
                {
                    default = Some(*value)
                }
                _ => return Err(at(site, &format!("unsupported MVC argument option {key}"))),
            }
        }
        let Some(name) = name.or(parameter.name) else {
            return Err(at(site, "translated MVC argument requires a name"));
        };
        if !required
            && default.is_none()
            && !matches!(ty, Type::Text | Type::BoxedInt | Type::FromString(_))
        {
            return Err(at(
                site,
                "optional primitive MVC argument requires an explicit default",
            ));
        }
        Ok((
            Self {
                name,
                query,
                required,
                default,
                ty,
            },
            site,
        ))
    }

    pub fn matches_path(self, path: &str) -> bool {
        self.query
            || !self.required
            || path.split('/').any(|segment| {
                segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) == Some(self.name)
            })
    }

    pub fn resolve(self, inv: &Invocation) -> Result<Resolved, HandlerError> {
        let raw = if self.query {
            let bracketed = format!("{}[]", self.name);
            let multi = inv
                .request
                .param_values(self.name)
                .or_else(|| inv.request.param_values(&bracketed));
            if let Some(values) = multi {
                if values.len() == 1 && values[0].is_empty() {
                    self.default
                        .map(str::to_owned)
                        .or_else(|| Some(String::new()))
                } else if matches!(self.ty, Type::Text) {
                    Some(values.join(","))
                } else {
                    values.first().cloned()
                }
            } else {
                self.default.map(str::to_owned)
            }
        } else {
            args::path_variable_opt::<String>(inv, self.name)?
        };
        let raw = raw.filter(|text| matches!(self.ty, Type::Text) || !text.is_empty());
        let Some(raw) = raw else {
            return if self.required {
                Err(if self.query {
                    MvcError::MissingParameter(self.name.into())
                } else {
                    MvcError::MissingPathVariable(self.name.into())
                }
                .into())
            } else {
                Ok(Resolved::Value(Value::Null))
            };
        };
        let value = match self.ty {
            Type::Text => return Ok(Resolved::Text(raw)),
            Type::FromString(member) => return Ok(Resolved::FromString(member, raw)),
            Type::BoxedInt => {
                return java_number(&raw)
                    .and_then(|v| i32::try_from(v).ok())
                    .map(Resolved::BoxedInt)
                    .ok_or_else(|| {
                        MvcError::TypeMismatch {
                            name: self.name.into(),
                            value: raw,
                        }
                        .into()
                    });
            }
            Type::Int => java_number(&raw)
                .and_then(|n| i32::try_from(n).ok())
                .map(Value::Int),
            Type::Long => java_number(&raw).map(Value::Long),
            Type::Boolean => match raw.trim().to_ascii_lowercase().as_str() {
                "true" | "on" | "yes" | "1" => Some(Value::Boolean(true)),
                "false" | "off" | "no" | "0" => Some(Value::Boolean(false)),
                _ => None,
            },
        };
        value.map(Resolved::Value).ok_or_else(|| {
            MvcError::TypeMismatch {
                name: self.name.into(),
                value: raw,
            }
            .into()
        })
    }
}
