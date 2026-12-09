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
const ENTITY_SIGNATURE: &str = "Lorg/springframework/http/ResponseEntity<";

#[derive(Clone)]
pub(super) struct Response {
    entity: bool,
    status: Option<u16>,
    object: Option<Arc<ObjectBody>>,
}

struct ObjectBody {
    json: ultrafast_jackson::WritePlan,
    xml: Option<ultrafast_oxm_host::Plan>,
}

impl ObjectBody {
    fn plan(
        metadata: &AppMetadata,
        returns: &str,
        source: &AnnotationSite,
        used: &mut UsedSites,
    ) -> Result<Self, String> {
        let class = returns
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .map(|s| s.replace('/', "."))
            .ok_or_else(|| {
                at(
                    source,
                    "translated JSON response requires a concrete reference type",
                )
            })?;
        let has_class = |name| {
            metadata
                .classpath
                .iter()
                .any(|item| item.binary_name == name)
        };
        if !has_class(ultrafast_jackson::MAPPER) {
            return Err(at(source, "translated JSON response requires Jackson 3"));
        }
        let json = ultrafast_jackson::WritePlan::for_class(metadata, &class)
            .map_err(|error| at(source, &error))?;
        let xml = ultrafast_oxm_host::Plan::for_class(metadata, &class)?;
        if let Some(xml) = &xml {
            for name in [
                "jakarta.xml.bind.JAXBContext",
                "org.glassfish.jaxb.runtime.v2.ContextFactory",
            ] {
                if !has_class(name) {
                    return Err(at(
                        source,
                        &format!("translated JAXB response requires {name}"),
                    ));
                }
            }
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
        }
        Ok(Self { json, xml })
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
        let producible = if self.xml.is_some() {
            &producible[..]
        } else {
            &producible[..2]
        };
        let Negotiated::Selected(ty) = negotiate(&accepted, producible) else {
            return Ok(Reply::empty().with_status(406u16));
        };
        let bytes = if ty.get_subtype() == "json" || ty.get_subtype().ends_with("+json") {
            self.json
                .write(heap, value)
                .map_err(|thrown| handler_error(heap, thrown))?
                .into_bytes()
        } else {
            self.xml
                .as_ref()
                .ok_or_else(|| io::Error::other("missing negotiated XML converter"))?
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
                    "NO_CONTENT" => 204,
                    "BAD_REQUEST" => 400,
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
        let entity = returns == ENTITY;
        let returns = if entity {
            method
                .generic_signature
                .and_then(|sig| sig.rsplit_once(')').map(|(_, ret)| ret))
                .and_then(|sig| sig.strip_prefix(ENTITY_SIGNATURE))
                .and_then(|sig| sig.strip_suffix(">;"))
                .filter(|sig| sig.starts_with('L') && sig.ends_with(';') && !sig.contains('<'))
                .ok_or_else(|| {
                    at(
                        annotated,
                        "translated ResponseEntity requires a concrete body type",
                    )
                })?
        } else {
            returns
        };
        let object = match returns {
            STRING if entity || default_body || body.is_some() => None,
            "V" if default_body || body.is_some() || site(method.annotations, STATUS).is_some() => {
                None
            }
            _ if entity || default_body || body.is_some() => {
                let metadata = metadata
                    .ok_or_else(|| at(annotated, "unsupported translated advice body type"))?;
                Some(Arc::new(ObjectBody::plan(
                    metadata, returns, annotated, used,
                )?))
            }
            _ => {
                return Err(at(
                    annotated,
                    "translated response requires a supported body or explicit status",
                ));
            }
        };
        if method.modifiers & (0x0002 | 0x0008 | 0x0400) != 0 {
            return Err(at(
                annotated,
                "translated response requires an accessible instance handler",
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
        let (status, value) = if self.entity && value != Value::Null {
            let (status, body) = ultrafast_spring_adapters::http::response_parts(heap, value)
                .map_err(|thrown| handler_error(heap, thrown))?;
            (Some(status), body)
        } else {
            (self.status, value)
        };
        let mut reply = if matches!(value, Value::Null | Value::Void) {
            Reply::empty()
        } else if let Some(object) = &self.object {
            object.reply(
                heap,
                value,
                request.ok_or_else(|| io::Error::other("missing negotiated response request"))?,
            )?
        } else {
            let units = heap
                .string_units(value)
                .ok_or_else(|| io::Error::other("translated response body is not a String"))?;
            Reply::value(String::from_utf16(units)?)
        };
        if reply.status.is_none() {
            reply.status = status.map(Into::into);
        }
        Ok(reply)
    }
}

pub(super) struct Advice {
    pub bean: String,
    pub(super) local: bool,
    exception: &'static str,
    member: MemberId<'static>,
    pass_exception: bool,
    response: Response,
}

impl Advice {
    pub fn plan(
        bean: &str,
        method: &'static MethodMetadata,
        declaration: Option<&'static AnnotationSite>,
        used: &mut UsedSites,
    ) -> Result<Option<Self>, String> {
        let Some(annotation) = site(method.annotations, EXCEPTION) else {
            return Ok(None);
        };
        if let Some(declaration) = declaration
            && !declaration.arguments.iter().all(|(name, value)| {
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
            })
        {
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
            local: declaration.is_none(),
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

    pub fn resolve(
        &self,
        host: &mut dyn AppHost,
        receiver: Value,
        thrown: Thrown,
    ) -> Result<Reply, HandlerError> {
        self.resolve_in_heap(host.heap(), receiver, thrown)
    }

    pub fn resolve_in_heap(
        &self,
        heap: &mut Heap,
        receiver: Value,
        thrown: Thrown,
    ) -> Result<Reply, HandlerError> {
        let matches = |advice: &Advice, heap: &Heap| heap.is_instance(thrown.0, advice.exception);
        let mut best: Option<&(Advice, Value)> = None;
        for entry in &self.0 {
            if (!entry.0.local || entry.1 == receiver)
                && matches(&entry.0, heap)
                && best.is_none_or(|(prior, _)| {
                    (entry.0.local && !prior.local)
                        || (entry.0.local == prior.local
                            && heap.is_assignable(entry.0.exception, prior.exception))
                })
            {
                best = Some(entry);
            }
        }
        let Some((advice, receiver)) = best else {
            return Err(super::body::default_error(heap, thrown)
                .unwrap_or_else(|| handler_error(heap, thrown)));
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
