use std::path::Path;
use std::sync::Arc;

use ultrafast_data_host::page_request_of;
use ultrafast_generated::{
    new_host,
    runtime::{AnnotationValue, Value},
};
use ultrafast_mvc_host::{
    body::{BodyError, RequestBody},
    pageable::{PAGEABLE_DESCRIPTOR, Resolver},
    route_mapping,
};
use ultrafast_webmvc::{
    Dispatcher, HandlerMethod, Reply, Request, RequestMappingInfo,
    web::{HttpHeaders, HttpMethod},
};

fn main() {
    let mut host = new_host().unwrap();
    let metadata = host.metadata();
    let controller = metadata
        .classes
        .iter()
        .find(|class| class.name == "RequestProbe")
        .unwrap();
    let instance = host.construct(controller.name, "()V", &[]).unwrap();
    let factory = controller
        .methods
        .iter()
        .find(|method| method.id.name == "pageNames")
        .unwrap();
    let customizer = host.invoke(factory.id, Some(instance), &[]).unwrap();
    let pageable = Resolver::install(host.heap(), customizer).unwrap();

    let mut dispatcher = Dispatcher::builder();
    for method in controller.methods {
        let Some((site, verb)) = route_mapping(method).unwrap() else {
            continue;
        };
        let paths = site
            .arguments
            .iter()
            .filter_map(|(name, value)| match (*name, value) {
                (
                    "path" | "value",
                    AnnotationValue::Array([AnnotationValue::Constant("STRING", path)]),
                ) => Some(*path),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(paths.len(), 1);
        let mapping = RequestMappingInfo::paths(&paths)
            .methods(&[verb])
            .build()
            .unwrap();
        dispatcher = dispatcher.route(
            mapping.clone(),
            HandlerMethod {
                name: method.id.name.to_owned(),
                mapping,
                response_status: None,
                invoke: Arc::new(|_| panic!("the request owner must invoke translated methods")),
            },
        );
    }
    let dispatcher = dispatcher.build();
    let cases = std::env::args_os().nth(1).unwrap();
    for line in std::fs::read_to_string(Path::new(&cases)).unwrap().lines() {
        let [verb, uri, content_type, content] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("bad fixture line: {line}")
        };
        let mut headers = HttpHeaders::new();
        if content_type != "-" {
            headers.set(HttpHeaders::CONTENT_TYPE, content_type);
        }
        let body = if content == "-" {
            Vec::new()
        } else {
            (0..content.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&content[i..i + 2], 16).unwrap())
                .collect()
        };
        let request = Request::new(HttpMethod::value_of(verb), uri, headers, body.into());
        let (response, _) = futures_executor::block_on(dispatcher.dispatch_using(
            request,
            |handler, invocation| {
                let request = &invocation.request;
                let method = controller
                    .methods
                    .iter()
                    .find(|method| method.id.name == handler.name)
                    .unwrap();
                let mut args = Vec::new();
                for parameter in method.parameters {
                    let value = if let Some((body, _)) = RequestBody::plan(parameter).unwrap() {
                        match body.resolve(host.heap(), request, |_, _, _, _| {
                            panic!("String converter already handles the body")
                        }) {
                            Ok(value) => value,
                            Err(BodyError::Unreadable) => {
                                return Some(Ok(Reply::empty().with_status(400_u16)));
                            }
                            Err(error) => panic!("unexpected conversion error: {error:?}"),
                        }
                    } else if parameter.descriptor == PAGEABLE_DESCRIPTOR {
                        let (page, size) = pageable.page_and_size(request);
                        page_request_of(host.heap(), &[Value::Int(page), Value::Int(size)]).unwrap()
                    } else {
                        panic!("unplanned fixture argument: {}", parameter.descriptor)
                    };
                    args.push(value);
                }
                let value = host.invoke(method.id, Some(instance), &args).unwrap();
                let text = String::from_utf16(host.heap().string_units(value).unwrap()).unwrap();
                Some(Ok(Reply::value(text)))
            },
        ));
        let status = response.status().value();
        println!(
            "{status}\t{}",
            if status < 400 {
                response.body_text()
            } else {
                String::new()
            }
        );
    }
}
