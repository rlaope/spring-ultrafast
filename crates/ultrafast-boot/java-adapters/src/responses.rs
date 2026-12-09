//! Return-value and exception-handler planning for translated MVC methods.
use std::{collections::BTreeMap, io, sync::Arc};
use ultrafast_boot::web::mvc::{
    HandlerError, Reply, Request,
    condition::accepted_media_types,
    web::{
        MediaType,
        codec::{Negotiated, negotiate},
    },
};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppHost, AppMetadata, Heap, MemberId, MethodMetadata, Thrown,
    Value,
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

#[derive(Clone)]
pub(super) struct Response {
    entity: bool,
    status: Option<u16>,
    object: Option<Arc<ObjectBody>>,
}

struct ObjectBody {
    json: super::json::Plan,
    xml: ultrafast_oxm_host::Plan,
}

impl ObjectBody {
    fn plan(
        metadata: &AppMetadata,
        returns: &str,
        source: &AnnotationSite,
        used: &mut UsedSites,
    ) -> Result<Option<Arc<Self>>, String> {
        let Some(class) = returns
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .map(|s| s.replace('/', "."))
        else {
            return Ok(None);
        };
        let Some(xml) = ultrafast_oxm_host::Plan::for_class(metadata, &class)? else {
            return Ok(None);
        };
        for name in [
            "jakarta.xml.bind.JAXBContext",
            "org.glassfish.jaxb.runtime.v2.ContextFactory",
            "tools.jackson.databind.ObjectMapper",
        ] {
            if !metadata
                .classpath
                .iter()
                .any(|item| item.binary_name == name)
            {
                return Err(at(
                    source,
                    &format!("translated JSON/JAXB response requires {name}"),
                ));
            }
        }
        let json = super::json::Plan::for_class(metadata, &class).map_err(|e| at(source, &e))?;
        for class in metadata.classes {
            for site in class
                .annotations
                .iter()
                .chain(class.methods.iter().flat_map(|method| method.annotations))
            {
                if xml.handles(site) {
                    allow(used, site);
                }
            }
        }
        Ok(Some(Arc::new(Self { json, xml })))
    }

    fn reply(
        &self,
        heap: &mut Heap,
        value: Value,
        request: &Request,
    ) -> Result<Reply, HandlerError> {
        let producible = [
            "application/json",
            "application/*+json",
            "application/xml",
            "text/xml",
            "application/*+xml",
        ]
        .map(|text| MediaType::parse_media_type(text).expect("constant media type"));
        let Ok(accepted) = accepted_media_types(request) else {
            return Ok(Reply::empty().with_status(406u16));
        };
        let Negotiated::Selected(ty) = negotiate(&accepted, &producible) else {
            return Ok(Reply::empty().with_status(406u16));
        };
        let bytes = if ty.get_subtype() == "json" || ty.get_subtype().ends_with("+json") {
            let json = self
                .json
                .serialize(heap, value)
                .map_err(|thrown| handler_error(heap, thrown))?;
            serde_json::to_vec(&json)?
        } else {
            self.xml
                .marshal(heap, value)
                .map_err(|thrown| handler_error(heap, thrown))?
        };
        Ok(Reply::bytes(bytes, Some(ty)))
    }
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
        metadata: Option<&AppMetadata>,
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
        let object = if !entity && returns != STRING && (default_body || body.is_some()) {
            metadata
                .map(|metadata| ObjectBody::plan(metadata, returns, annotated, used))
                .transpose()?
                .flatten()
        } else {
            None
        };
        if !(entity || object.is_some() || returns == STRING && (default_body || body.is_some()))
            || method.modifiers & (0x0002 | 0x0008 | 0x0400) != 0
        {
            return Err(at(
                annotated,
                "translated response requires an accessible String body, ResponseEntity<String> or supported JAXB JavaBean handler",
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
        Ok(Self {
            entity,
            status,
            object,
        })
    }

    pub fn reply(
        &self,
        heap: &mut Heap,
        value: Value,
        request: Option<&Request>,
    ) -> Result<Reply, HandlerError> {
        if let Some(object) = &self.object {
            let mut reply = if value == Value::Null {
                Reply::empty()
            } else {
                object.reply(
                    heap,
                    value,
                    request
                        .ok_or_else(|| io::Error::other("missing negotiated response request"))?,
                )?
            };
            if reply.status.is_none() {
                reply.status = self.status.map(Into::into);
            }
            return Ok(reply);
        }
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
        let response = Response::plan(method, annotation, false, used, None)?;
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
        self.resolve_in_heap(host.heap(), thrown)
    }

    pub fn resolve_in_heap(&self, heap: &mut Heap, thrown: Thrown) -> Result<Reply, HandlerError> {
        let matches = |advice: &Advice, heap: &Heap| heap.is_instance(thrown.0, advice.exception);
        let mut best: Option<&(Advice, Value)> = None;
        for entry in &self.0 {
            if matches(&entry.0, heap)
                && best
                    .is_none_or(|(prior, _)| heap.is_assignable(entry.0.exception, prior.exception))
            {
                best = Some(entry);
            }
        }
        let Some((advice, receiver)) = best else {
            return Err(handler_error(heap, thrown));
        };
        let args = [thrown.0];
        let value = heap
            .app_invoke(
                advice.member,
                Some(*receiver),
                if advice.pass_exception { &args } else { &[] },
            )
            .map_err(|_| handler_error(heap, thrown))?;
        advice.response.reply(heap, value, None)
    }
}

pub(super) fn handler_error(heap: &Heap, thrown: Thrown) -> HandlerError {
    let class = heap.class(thrown.0).unwrap_or("java.lang.Throwable");
    io::Error::other(format!("translated handler threw {class}")).into()
}
