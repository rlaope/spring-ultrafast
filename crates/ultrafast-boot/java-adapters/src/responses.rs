//! Return-value and exception-handler planning for translated MVC methods.
use std::{collections::BTreeMap, io};
use ultrafast_boot::web::mvc::{HandlerError, Reply};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppHost, Heap, MemberId, MethodMetadata, Thrown, Value,
};

use super::{
    beans::site,
    servlet::{UsedSites, at},
};

pub(crate) const ADVICE: &str = "org.springframework.web.bind.annotation.ControllerAdvice";
const EXCEPTION: &str = "org.springframework.web.bind.annotation.ExceptionHandler";
pub(super) const BODY: &str = "org.springframework.web.bind.annotation.ResponseBody";
const STATUS: &str = "org.springframework.web.bind.annotation.ResponseStatus";
const STRING: &str = "Ljava/lang/String;";
const ENTITY: &str = "Lorg/springframework/http/ResponseEntity;";
const STRING_ENTITY: &str = "Lorg/springframework/http/ResponseEntity<Ljava/lang/String;>;";

#[derive(Clone, Copy)]
pub(super) struct Response {
    entity: bool,
    status: Option<u16>,
}

fn allow(used: &mut UsedSites, annotation: &AnnotationSite) {
    used.insert((annotation.target, annotation.name));
}

fn status(annotation: &AnnotationSite) -> Result<u16, String> {
    let mut selected = None;
    for (key, value) in annotation.arguments {
        match (*key, value) {
            ("reason", AnnotationValue::Constant("STRING", "")) => {}
            ("value" | "code", AnnotationValue::Enum(name)) => {
                let name = name.rsplit(['.', '#']).next().unwrap_or(name);
                let code = match name {
                    // Both aliases have this default. An explicit non-default wins.
                    "INTERNAL_SERVER_ERROR" => continue,
                    "CREATED" => 201,
                    "NOT_FOUND" => 404,
                    _ => return Err(at(annotation, "unsupported translated response status")),
                };
                if selected.replace(code).is_some_and(|prior| prior != code) {
                    return Err(at(annotation, "conflicting @ResponseStatus aliases"));
                }
            }
            _ => {
                return Err(at(
                    annotation,
                    "unsupported translated @ResponseStatus option",
                ));
            }
        }
    }
    selected.ok_or_else(|| {
        at(
            annotation,
            "translated @ResponseStatus requires a supported explicit status",
        )
    })
}

impl Response {
    pub fn plan(
        method: &MethodMetadata,
        annotated: &AnnotationSite,
        default_body: bool,
        used: &mut UsedSites,
    ) -> Result<Self, String> {
        let body = site(method.annotations, BODY);
        let (_, returns) = method
            .id
            .descriptor
            .split_once(')')
            .ok_or_else(|| at(annotated, "invalid handler descriptor"))?;
        let entity = returns == ENTITY
            && method
                .generic_signature
                .is_some_and(|sig| sig.ends_with(STRING_ENTITY));
        if !(entity || returns == STRING && (default_body || body.is_some()))
            || method.modifiers & (0x0002 | 0x0008 | 0x0400) != 0
        {
            return Err(at(
                annotated,
                "translated response requires an accessible String body or ResponseEntity<String> handler",
            ));
        }
        if let Some(body) = body {
            allow(used, body);
        }
        let status = site(method.annotations, STATUS)
            .map(|annotation| {
                let code = status(annotation)?;
                allow(used, annotation);
                Ok::<_, String>(code)
            })
            .transpose()?;
        Ok(Self { entity, status })
    }

    pub fn reply(self, heap: &mut Heap, value: Value) -> Result<Reply, HandlerError> {
        let (status, value) = if self.entity && value != Value::Null {
            let (status, body) = ultrafast_spring_adapters::http::response_parts(heap, value)
                .map_err(|thrown| handler_error(heap, thrown))?;
            (Some(status), body)
        } else {
            (self.status, value)
        };
        let mut reply = if value == Value::Null {
            Reply::empty()
        } else {
            let units = heap
                .string_units(value)
                .ok_or_else(|| io::Error::other("translated response body is not a String"))?;
            Reply::value(String::from_utf16(units)?)
        };
        reply.status = status.map(Into::into);
        Ok(reply)
    }
}

pub(super) struct Advice {
    pub bean: String,
    exception: &'static str,
    member: MemberId<'static>,
    pass_exception: bool,
    response: Response,
}

impl Advice {
    pub fn plan(
        bean: &str,
        method: &'static MethodMetadata,
        declaration: &'static AnnotationSite,
        used: &mut UsedSites,
    ) -> Result<Option<Self>, String> {
        let Some(annotation) = site(method.annotations, EXCEPTION) else {
            return Ok(None);
        };
        if !declaration.arguments.iter().all(|(name, value)| {
            matches!(
                (*name, value),
                ("name", AnnotationValue::Constant("STRING", _))
                    | (
                        "value"
                            | "basePackages"
                            | "basePackageClasses"
                            | "assignableTypes"
                            | "annotations",
                        AnnotationValue::Array([])
                    )
            )
        }) {
            return Err(at(
                declaration,
                "translated @ControllerAdvice requires global scope",
            ));
        }
        let mut exception = None;
        for (name, value) in annotation.arguments {
            match (*name, value) {
                ("value" | "exception" | "produces", AnnotationValue::Array([])) => {}
                (
                    "value" | "exception",
                    AnnotationValue::Array([AnnotationValue::Class(class)]),
                ) => {
                    if exception
                        .replace(*class)
                        .is_some_and(|prior| prior != *class)
                    {
                        return Err(at(
                            annotation,
                            "conflicting @ExceptionHandler class aliases",
                        ));
                    }
                }
                _ => {
                    return Err(at(
                        annotation,
                        "translated @ExceptionHandler requires one explicit exception class",
                    ));
                }
            }
        }
        let Some(exception) = exception else {
            return Err(at(
                annotation,
                "translated @ExceptionHandler needs an explicit exception class",
            ));
        };
        let pass_exception = match method.parameters {
            [] => false,
            [parameter]
                if parameter.annotations.is_empty()
                    && parameter.descriptor == format!("L{};", exception.replace('.', "/")) =>
            {
                true
            }
            _ => {
                return Err(at(
                    annotation,
                    "translated @ExceptionHandler accepts only its declared exception argument",
                ));
            }
        };
        let response = Response::plan(method, annotation, false, used)?;
        allow(used, annotation);
        Ok(Some(Self {
            bean: bean.into(),
            exception,
            member: method.id,
            pass_exception,
            response,
        }))
    }

    pub fn exception(&self) -> &'static str {
        self.exception
    }
}

pub(super) struct ExceptionHandlers(Vec<(Advice, Value)>);

impl ExceptionHandlers {
    pub fn new(plans: Vec<Advice>, beans: &BTreeMap<String, Value>) -> Result<Self, String> {
        plans
            .into_iter()
            .map(|plan| {
                let receiver = *beans
                    .get(&plan.bean)
                    .ok_or_else(|| format!("unregistered advice {}", plan.bean))?;
                Ok((plan, receiver))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
    }

    pub fn resolve(&self, host: &mut dyn AppHost, thrown: Thrown) -> Result<Reply, HandlerError> {
        let matches = |advice: &Advice, heap: &Heap| heap.is_instance(thrown.0, advice.exception);
        let mut best: Option<&(Advice, Value)> = None;
        for entry in &self.0 {
            if matches(&entry.0, host.heap())
                && best.is_none_or(|(prior, _)| {
                    host.heap()
                        .is_assignable(entry.0.exception, prior.exception)
                })
            {
                best = Some(entry);
            }
        }
        let Some((advice, receiver)) = best else {
            return Err(handler_error(host.heap(), thrown));
        };
        let args = [thrown.0];
        let value = host
            .invoke(
                advice.member,
                Some(*receiver),
                if advice.pass_exception { &args } else { &[] },
            )
            .map_err(|_| handler_error(host.heap(), thrown))?;
        advice.response.reply(host.heap(), value)
    }
}

pub(super) fn handler_error(heap: &Heap, thrown: Thrown) -> HandlerError {
    let class = heap.class(thrown.0).unwrap_or("java.lang.Throwable");
    io::Error::other(format!("translated handler threw {class}")).into()
}
