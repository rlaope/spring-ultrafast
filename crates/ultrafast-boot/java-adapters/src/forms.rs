//! Bind servlet form parameters into a translated bean, then validate that bean.
use ultrafast_boot::web::mvc::Request;
use ultrafast_thymeleaf::{Binding, FieldError, Value as SpelValue};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, Field, Heap, JavaResult, MemberId,
    MethodMetadata, Origin, Value,
};

use super::{
    beans::site,
    servlet::{UsedSites, at},
    validation, views,
};

pub(super) const MODEL_ATTRIBUTE: &str = "org.springframework.web.bind.annotation.ModelAttribute";
pub(super) const INIT_BINDER: &str = "org.springframework.web.bind.annotation.InitBinder";
const DATE_FORMAT: &str = "org.springframework.format.annotation.DateTimeFormat";
const ISO: &str = "org.springframework.format.annotation.DateTimeFormat.ISO";
const BINDER: &str = "org.springframework.web.bind.WebDataBinder";
const DATA_BINDER: &str = "org.springframework.validation.DataBinder";
const BINDING: &str = "org.springframework.validation.BindingResult";
const VALIDATOR: &str = "org.springframework.validation.Validator";
const ERRORS: &str = "org.springframework.validation.Errors";
const BEAN_RESULT: &str = "org.springframework.validation.BeanPropertyBindingResult";
const LOCAL_DATE: &str = "Ljava/time/LocalDate;";
const STRING: &str = "Ljava/lang/String;";
pub(super) const BINDING_DESCRIPTOR: &str = "Lorg/springframework/validation/BindingResult;";
pub(super) const VALID: &str = "jakarta.validation.Valid";

pub fn binder_type(heap: &mut Heap) {
    heap.set_parents(DATA_BINDER, &["java.lang.Object"]);
    heap.set_parents(BINDER, &[DATA_BINDER]);
    heap.register_virtual(
        BINDER,
        "setAllowedFields(java.lang.String[])",
        set_allowed_fields,
    );
    heap.register_virtual(
        BINDER,
        "setValidator(org.springframework.validation.Validator)",
        set_validator,
    );
}

pub fn validator_type(heap: &mut Heap) {
    heap.set_parents(VALIDATOR, &["java.lang.Object"]);
}

pub fn binding_type(heap: &mut Heap) {
    heap.set_parents(ERRORS, &["java.lang.Object"]);
    heap.set_parents(BINDING, &[ERRORS]);
    heap.set_parents(BEAN_RESULT, &[BINDING]);
    heap.register_virtual(BEAN_RESULT, "hasErrors()", has_errors);
    heap.register_virtual(
        BEAN_RESULT,
        "rejectValue(java.lang.String,java.lang.String)",
        reject_value,
    );
    heap.register_virtual(
        BEAN_RESULT,
        "rejectValue(java.lang.String,java.lang.String,java.lang.String)",
        reject_value_message,
    );
}

pub fn date_annotation_type(heap: &mut Heap) {
    heap.set_parents(DATE_FORMAT, &["java.lang.annotation.Annotation"]);
}

pub fn date_iso_type(heap: &mut Heap) {
    heap.set_parents(ISO, &["java.lang.Enum"]);
}

pub fn date_iso_date(heap: &mut Heap) -> JavaResult {
    heap.initialize(ISO, |heap| {
        let value = heap.object(
            ISO,
            &[
                Field::new("$enum_name", "java.lang.String"),
                Field::new("$enum_ordinal", "int"),
            ],
        );
        let name = heap.intern(&[68, 65, 84, 69]);
        heap.put(value, "$enum_name", name)?;
        heap.put(value, "$enum_ordinal", Value::Int(0))?;
        heap.set_static(
            "org.springframework.format.annotation.DateTimeFormat.ISO#DATE",
            value,
        );
        Ok(())
    })?;
    heap.get_static("org.springframework.format.annotation.DateTimeFormat.ISO#DATE")
}

struct Binder {
    allowed: Vec<String>,
    target: Value,
    validator: Option<Value>,
}

pub fn set_validator(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [validator] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let target = heap.native_mut::<Binder>(receiver)?.target;
    if validator != Value::Null {
        let Some(class) = heap.class(target).map(str::to_owned) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let class_object = heap.class_object(&class);
        if heap.invoke_virtual(validator, "supports(java.lang.Class)", &[class_object])?
            != Value::Boolean(true)
        {
            let describe = |heap: &mut Heap, object| {
                let text = heap.invoke_virtual(object, "toString()", &[])?;
                views::string(heap, text)
            };
            let validator = describe(heap, validator)?;
            let target = describe(heap, target)?;
            return Err(heap.throw_with_message(
                "java.lang.IllegalStateException",
                &format!("Invalid target for Validator [{validator}]: {target}"),
            ));
        }
    }
    heap.native_mut::<Binder>(receiver)?.validator = Some(validator);
    Ok(Value::Void)
}

pub fn set_allowed_fields(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [array] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let mut allowed = Vec::new();
    if array != Value::Null {
        let Value::Int(len) = heap.array_length(array)? else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        for index in 0..len {
            let value = heap.array_get(array, index)?;
            allowed.push(views::string(heap, value)?);
        }
    }
    heap.native_mut::<Binder>(receiver)?.allowed = allowed;
    Ok(Value::Void)
}

struct BindingState {
    target: Value,
    name: String,
    result: Binding,
}

pub fn has_errors(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        !heap
            .native_mut::<BindingState>(receiver)?
            .result
            .errors
            .is_empty(),
    ))
}

pub fn reject_value(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [field, code] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    reject_value_message(heap, receiver, &[field, code, Value::Null])
}

pub fn reject_value_message(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [field, code, fallback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let code = views::string(heap, code)?;
    let fallback = (fallback != Value::Null)
        .then(|| views::string(heap, fallback))
        .transpose()?;
    let (target, name) = {
        let state = heap.native_mut::<BindingState>(receiver)?;
        (state.target, state.name.clone())
    };
    let field = (field != Value::Null)
        .then(|| views::string(heap, field))
        .transpose()?;
    let (error, mut codes) = if let Some(field) = field.filter(|field| !field.is_empty()) {
        let descriptor = bean_field_type(heap, target, &field)?;
        let mut codes = vec![format!("{code}.{name}.{field}"), format!("{code}.{field}")];
        if let Some(class) = descriptor
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
        {
            codes.push(format!("{code}.{}", class.replace('/', ".")));
        } else if let Some(primitive) = match descriptor {
            "Z" => Some("boolean"),
            "B" => Some("byte"),
            "C" => Some("char"),
            "S" => Some("short"),
            "I" => Some("int"),
            "J" => Some("long"),
            "F" => Some("float"),
            "D" => Some("double"),
            _ => None,
        } {
            codes.push(format!("{code}.{primitive}"));
        }
        (FieldError::field(field, ""), codes)
    } else {
        (FieldError::global(""), vec![format!("{code}.{name}")])
    };
    codes.push(code);
    heap.native_mut::<BindingState>(receiver)?
        .result
        .errors
        .push(error.with_codes(codes, fallback));
    Ok(Value::Void)
}

fn bean_field_type(heap: &mut Heap, target: Value, field: &str) -> JavaResult<&'static str> {
    let getter = heap.app_metadata().and_then(|metadata| {
        let mut class = heap.class(target);
        let first = field.chars().next()?;
        let suffix = format!("{}{}", first.to_uppercase(), &field[first.len_utf8()..]);
        let getter = format!("get{suffix}");
        let is = format!("is{suffix}");
        while let Some(name) = class {
            let declared = metadata.classes.iter().find(|class| class.name == name)?;
            if let Some(getter) = declared
                .methods
                .iter()
                .filter(|m| m.modifiers & (0x0001 | 0x0008) == 1)
                .find_map(|m| {
                    let ret = m.id.descriptor.strip_prefix("()")?;
                    ((m.id.name == getter && ret != "V") || (m.id.name == is && ret == "Z"))
                        .then_some((m.id, ret))
                })
            {
                return Some(getter);
            }
            class = declared.superclass;
        }
        None
    });
    let (getter, descriptor) = getter.ok_or_else(|| {
        heap.throw_with_message(
            "org.springframework.beans.NotReadablePropertyException",
            &format!("Bean property '{field}' is not readable"),
        )
    })?;
    // BeanPropertyBindingResult reads the rejected property even when the view never renders.
    heap.app_invoke(getter, Some(target), &[])?;
    Ok(descriptor)
}

pub(super) fn binding_copy(heap: &mut Heap, receiver: Value) -> JavaResult<Binding> {
    Ok(heap.native_mut::<BindingState>(receiver)?.result.clone())
}

#[derive(Clone, Copy)]
struct Property {
    name: &'static str,
    setter: MemberId<'static>,
    date: bool,
}

#[derive(Clone)]
pub(super) struct Form {
    pub name: String,
    pub index: usize,
    pub errors: Option<usize>,
    class: &'static str,
    initializer: Option<MemberId<'static>>,
    properties: Vec<Property>,
    valid: bool,
    bind: bool,
}

fn record(used: &mut UsedSites, site: &AnnotationSite) {
    used.insert((site.target, site.name));
}

pub(super) fn property_name(name: &str) -> String {
    let mut ch = name.chars();
    match ch.next() {
        Some(first)
            if !(first.is_uppercase() && ch.clone().next().is_some_and(char::is_uppercase)) =>
        {
            first.to_lowercase().chain(ch).collect()
        }
        _ => name.into(),
    }
}

fn date_field_options(site: &AnnotationSite) -> Result<(), String> {
    let mut iso_date = false;
    for (name, value) in site.arguments {
        match (*name, value) {
            ("iso", AnnotationValue::Enum(value))
                if value.rsplit(['.', '#']).next() == Some("DATE") =>
            {
                iso_date = true
            }
            ("pattern", AnnotationValue::Constant("STRING", ""))
            | ("style", AnnotationValue::Constant("STRING", "SS"))
            | ("fallbackPatterns", AnnotationValue::Array([])) => {}
            _ => {
                return Err(at(
                    site,
                    "translated LocalDate field only supports the ISO DATE formatter",
                ));
            }
        }
    }
    if !iso_date {
        return Err(at(site, "translated LocalDate field requires ISO DATE"));
    }
    Ok(())
}

fn properties(
    class: &ClassMetadata,
    annotation: &AnnotationSite,
    valid: bool,
    used: &mut UsedSites,
) -> Result<Vec<Property>, String> {
    let mut result = Vec::new();
    for field in class
        .fields
        .iter()
        .filter(|field| field.modifiers & 0x0008 == 0)
    {
        let name = field.id.name;
        let mut chars = name.chars();
        let Some(first) = chars.next() else {
            continue;
        };
        let setter = format!("set{}{}", first.to_uppercase(), chars.as_str());
        let Some(method) = class.methods.iter().find(|method| {
            method.id.name == setter
                && method.modifiers & (0x0001 | 0x0008) == 0x0001
                && method.id.descriptor == format!("({})V", field.id.descriptor)
        }) else {
            continue;
        };
        let date = match field.id.descriptor {
            STRING => false,
            LOCAL_DATE => {
                let formatter = site(field.annotations, DATE_FORMAT).ok_or_else(|| {
                    at(
                        annotation,
                        "translated form LocalDate needs @DateTimeFormat",
                    )
                })?;
                date_field_options(formatter)?;
                record(used, formatter);
                true
            }
            _ => {
                return Err(at(
                    annotation,
                    "translated forms only bind String and ISO LocalDate properties",
                ));
            }
        };
        result.push(Property {
            name,
            setter: method.id,
            date,
        });
    }
    for setter in class.methods.iter().filter(|m| {
        m.modifiers & (0x0001 | 0x0008) == 0x0001
            && m.id.name.starts_with("set")
            && m.parameters.len() == 1
    }) {
        if !result.iter().any(|p| p.setter == setter.id) {
            return Err(at(
                annotation,
                "translated form setters must match supported declared fields",
            ));
        }
    }
    if valid {
        for field in class.fields {
            for site in field
                .annotations
                .iter()
                .filter(|site| site.name.starts_with("jakarta.validation.constraints."))
            {
                record(used, site);
            }
        }
    }
    Ok(result)
}

impl Form {
    pub fn plan(
        metadata: &AppMetadata,
        controller: &ClassMetadata,
        method: &MethodMetadata,
        used: &mut UsedSites,
    ) -> Result<Option<Self>, String> {
        let mut forms = method
            .parameters
            .iter()
            .enumerate()
            .filter_map(|(index, param)| {
                site(param.annotations, MODEL_ATTRIBUTE).map(|site| (index, param, site))
            });
        let Some((index, param, annotation)) = forms.next() else {
            return Ok(None);
        };
        if let Some((_, _, duplicate)) = forms.next() {
            return Err(at(duplicate, "translated handler permits one form bean"));
        }
        let valid = site(param.annotations, VALID);
        let errors = method
            .parameters
            .get(index + 1)
            .filter(|p| p.annotations.is_empty() && p.descriptor == BINDING_DESCRIPTOR)
            .map(|_| index + 1);
        let class = metadata.classes.iter().find(|class| matches!(class.origin, Origin::Source { .. }) && param.descriptor == format!("L{};", class.binary_name.replace('.', "/")))
            .filter(|class| class.enclosing.is_none() && class.modifiers & (0x0200 | 0x0400) == 0
                && class.superclass.is_none_or(|name| name == "java.lang.Object") && class.interfaces.is_empty()
                && class.methods.iter().any(|m| m.id.name == "<init>" && m.id.descriptor == "()V"))
            .ok_or_else(|| at(annotation, "translated form requires a top-level simple bean with a no-argument constructor"))?;
        let mut name = None;
        let mut bind = true;
        for (key, value) in annotation.arguments {
            match (*key, value) {
                ("name" | "value", AnnotationValue::Constant("STRING", "")) => {}
                ("name" | "value", AnnotationValue::Constant("STRING", value))
                    if !value.contains(['$', '#']) =>
                {
                    if name.replace(*value).is_some_and(|prior| prior != *value) {
                        return Err(at(annotation, "conflicting form name aliases"));
                    }
                }
                ("binding", AnnotationValue::Constant("BOOLEAN", value)) => bind = *value == "true",
                _ => {
                    return Err(at(
                        annotation,
                        "unsupported translated form annotation option",
                    ));
                }
            }
        }
        let name = name
            .map(str::to_owned)
            .unwrap_or_else(|| property_name(class.name.rsplit('.').next().unwrap_or(class.name)));
        let mut initializer = None;
        for method in controller.methods {
            let Some(binder) = site(method.annotations, INIT_BINDER) else {
                continue;
            };
            let matches = match binder.arguments {
                [("value", AnnotationValue::Array(list))] if list.iter().all(|v| matches!(v, AnnotationValue::Constant("STRING", _))) => {
                    list.is_empty() || list.iter().any(|v| matches!(v, AnnotationValue::Constant("STRING", value) if *value == name))
                }
                _ => return Err(at(binder, "unsupported translated @InitBinder options")),
            };
            if !matches {
                continue;
            }
            if method.id.descriptor != "(Lorg/springframework/web/bind/WebDataBinder;)V"
                || method.modifiers & (0x0002 | 0x0008 | 0x0400) != 0
                || initializer.replace(method.id).is_some()
            {
                return Err(at(
                    binder,
                    "translated form permits one accessible void @InitBinder(WebDataBinder)",
                ));
            }
            record(used, binder);
        }
        let properties = properties(class, annotation, valid.is_some(), used)?;
        if let Some(valid) = valid {
            record(used, valid);
        }
        record(used, annotation);
        Ok(Some(Self {
            name,
            index,
            errors,
            class: class.name,
            initializer,
            properties,
            valid: valid.is_some(),
            bind,
        }))
    }

    pub fn resolve(
        &self,
        heap: &mut Heap,
        receiver: Value,
        request: &Request,
    ) -> JavaResult<(Value, Value)> {
        let target = heap.app_construct(self.class, "()V", &[])?;
        let mut result = Binding::default();
        let mut validator = None;
        if self.bind || self.valid {
            binder_type(heap);
            let binder = heap.object(BINDER, &[]);
            heap.set_native(
                binder,
                Binder {
                    allowed: Vec::new(),
                    target,
                    validator: None,
                },
            )?;
            if let Some(init) = self.initializer {
                heap.app_invoke(init, Some(receiver), &[binder])?;
            }
            let binder = heap.native_mut::<Binder>(binder)?;
            validator = binder.validator;
            let allowed = std::mem::take(&mut binder.allowed);
            for property in self.properties.iter().filter(|p| {
                self.bind
                    && (allowed.is_empty() || allowed.iter().any(|rule| simple_match(rule, p.name)))
            }) {
                let values = request.param_values(property.name);
                let uri = request.path_variable(property.name);
                let raw = match values {
                    Some(v) if property.date => v.first().cloned(),
                    Some(v) => Some(v.join(",")),
                    None => uri.map(str::to_owned),
                };
                let Some(raw) = raw else {
                    continue;
                };
                let value = if property.date {
                    if raw.trim().is_empty() {
                        Value::Null
                    } else if let Some(date) = parse_date(heap, &raw) {
                        date
                    } else {
                        let name = property.name;
                        let message = format!(
                            "Failed to convert property value of type 'java.lang.String' to required type 'java.time.LocalDate' for property '{name}'; Failed to convert from type [java.lang.String] to type [@org.springframework.format.annotation.DateTimeFormat java.time.LocalDate] for value [{raw}]"
                        );
                        result
                            .errors
                            .push(FieldError::field(name, message).rejected(SpelValue::str(raw)));
                        continue;
                    }
                } else {
                    heap.string(raw.encode_utf16().collect())
                };
                heap.app_invoke(property.setter, Some(target), &[value])?;
            }
        }
        if self.valid && validator.is_none() {
            for violation in validation::validate(heap, target, &[], &|_| None)? {
                if !result.errors.iter().any(|error| {
                    error.field.as_deref() == Some(violation.path.as_str())
                        && error.rejected_value.is_some()
                }) {
                    result
                        .errors
                        .push(FieldError::field(violation.path, violation.message));
                }
            }
        }
        binding_type(heap);
        let errors = heap.object(BEAN_RESULT, &[]);
        heap.set_native(
            errors,
            BindingState {
                target,
                name: self.name.clone(),
                result,
            },
        )?;
        if self.valid
            && let Some(validator) = validator.filter(|v| *v != Value::Null)
        {
            heap.invoke_virtual(
                validator,
                "validate(java.lang.Object,org.springframework.validation.Errors)",
                &[target, errors],
            )?;
        }
        Ok((target, errors))
    }
}

fn simple_match(rule: &str, name: &str) -> bool {
    let Some((head, rest)) = rule.split_once('*') else {
        return rule == name;
    };
    let Some(name) = name.strip_prefix(head) else {
        return false;
    };
    let mut chunks = rest.split('*').peekable();
    let mut name = name;
    while let Some(chunk) = chunks.next() {
        if chunks.peek().is_none() {
            return name.ends_with(chunk);
        }
        let Some((_, next)) = name.split_once(chunk) else {
            return false;
        };
        name = next;
    }
    true
}

fn parse_date(heap: &mut Heap, raw: &str) -> Option<Value> {
    // ISO_LOCAL_DATE permits a signed extended year, but not a sign on a
    // positive four-digit year or a negative zero year.
    let (head, day) = raw.rsplit_once('-')?;
    let (year, month) = head.rsplit_once('-')?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if month.len() != 2 || day.len() != 2 || !digits(month) || !digits(day) {
        return None;
    }
    let magnitude = year.trim_start_matches(['+', '-']);
    if !(4..=10).contains(&magnitude.len())
        || !digits(magnitude)
        || (year.starts_with('+') && magnitude.len() <= 4)
        || (!year.starts_with(['+', '-']) && magnitude.len() != 4)
    {
        return None;
    }
    let y = year.parse::<i32>().ok()?;
    if year.starts_with('-') && y == 0 {
        return None;
    }
    ultrafast_jdk::time::local_date_type(heap);
    ultrafast_jdk::time::local_date_of(
        heap,
        &[
            Value::Int(y),
            Value::Int(month.parse().ok()?),
            Value::Int(day.parse().ok()?),
        ],
    )
    .ok()
}
