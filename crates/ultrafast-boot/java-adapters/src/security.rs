//! Production mounting for the translated servlet security policy.
use std::{collections::BTreeMap, sync::Arc};

use ultrafast_boot::web::mvc::{Dispatcher, HandlerError, Invocation, Reply, Request, Response};
use ultrafast_security_host::{dsl, servlet};
use ultrafast_translate::runtime::{Heap, JavaResult, Thrown, Value};

pub(super) const CONFIGURATION: &str =
    "org.springframework.security.config.annotation.web.configuration.WebSecurityConfiguration";
pub(super) const HTTP: &str =
    "Lorg/springframework/security/config/annotation/web/builders/HttpSecurity;";
pub(super) const CHAIN: &str = "Lorg/springframework/security/web/SecurityFilterChain;";
pub(super) const CUSTOMIZER: &str =
    "Lorg/springframework/security/config/annotation/web/configuration/WebSecurityCustomizer;";
pub(super) const PASSWORD_ENCODER: &str =
    "Lorg/springframework/security/crypto/password/PasswordEncoder;";

pub(super) struct Plan<'a> {
    pub chain: &'a str,
    pub customizer: Option<&'a str>,
}

#[derive(Clone, Copy)]
pub(super) struct Security {
    chain: Value,
    web: Value,
}

impl Plan<'_> {
    pub fn install(
        &self,
        heap: &mut Heap,
        beans: &BTreeMap<String, Value>,
    ) -> JavaResult<Security> {
        let chain = beans[self.chain];
        dsl::validate_chain(heap, chain)?;
        let customizer = self.customizer.map_or(Value::Null, |name| beans[name]);
        Ok(Security {
            chain,
            web: dsl::new_web(heap, customizer)?,
        })
    }
}

pub(super) type Handler =
    dyn Fn(&mut Heap, &Invocation) -> Result<Result<Reply, HandlerError>, Thrown> + Send + Sync;
pub(super) type Handlers = BTreeMap<String, Box<Handler>>;

struct Exchange {
    dispatcher: Dispatcher,
    request: Option<Request>,
    handlers: Arc<Handlers>,
    outcome: Option<(Response, Arc<Request>)>,
    unhandled: Option<Thrown>,
}

fn mvc(heap: &mut Heap, _: Value, servlet_response: Value, binding: Value) -> JavaResult<()> {
    let exchange = heap.native_mut::<Exchange>(binding)?;
    let dispatcher = exchange.dispatcher.clone();
    let handlers = Arc::clone(&exchange.handlers);
    let Some(request) = exchange.request.take() else {
        return Err(heap.throw_with_message(
            "java.lang.IllegalStateException",
            "servlet chain called MVC twice",
        ));
    };
    let mut unhandled = None;
    let outcome = tokio::runtime::Handle::current().block_on(dispatcher.dispatch_using(
        request,
        |handler, invocation| {
            handlers
                .get(&handler.name)
                .map(|route| match route(heap, invocation) {
                    Ok(reply) => reply,
                    Err(thrown) => {
                        unhandled = Some(thrown);
                        Err(std::io::Error::other("unhandled translated security exception").into())
                    }
                })
        },
    ));
    let exchange = heap.native_mut::<Exchange>(binding)?;
    exchange.unhandled = unhandled;
    let status = i32::from(outcome.0.status().value());
    let committed = !outcome.0.body().is_empty();
    exchange.outcome = Some(outcome);
    if let Some(thrown) = unhandled {
        return Err(thrown);
    }
    servlet::response_set_status(heap, servlet_response, status)?;
    if committed {
        servlet::response_commit(heap, servlet_response)?;
    }
    Ok(())
}

fn rejecting(request: Request, status: u16) -> (Response, Arc<Request>) {
    let mut response = Response::new();
    response.set_status(status);
    (response, Arc::new(request))
}

impl Security {
    pub fn dispatch(
        self,
        heap: &mut Heap,
        dispatcher: &Dispatcher,
        request: Request,
        handlers: Arc<Handlers>,
    ) -> (Response, Arc<Request>) {
        let method = request.method().to_string();
        let path = request.path().to_owned();
        if !ultrafast_security_host::dsl::firewall(&method, &path) {
            return rejecting(request, 400);
        }
        let Ok(ignored) = dsl::request_ignored(heap, self.web, &method, &path) else {
            return rejecting(request, 500);
        };
        let headers = request
            .headers()
            .iter()
            .flat_map(|(name, values)| {
                values
                    .iter()
                    .map(move |value| (name.to_owned(), value.to_owned()))
            })
            .collect::<Vec<_>>();
        let binding = heap.object("ultrafast.servlet.MvcExchange", &[]);
        if heap
            .set_native(
                binding,
                Exchange {
                    dispatcher: dispatcher.clone(),
                    request: Some(request),
                    handlers,
                    outcome: None,
                    unhandled: None,
                },
            )
            .is_err()
        {
            return rejecting(Request::get(&path), 500);
        }
        let status = dsl::dispatch(
            heap,
            self.web,
            self.chain,
            (&method, &path),
            headers,
            binding,
            mvc,
        );
        let Ok(exchange) = heap.native_mut::<Exchange>(binding) else {
            return rejecting(Request::get(&path), 500);
        };
        let unhandled = exchange.unhandled.is_some();
        let (mut response, request) = exchange.outcome.take().unwrap_or_else(|| {
            (
                Response::new(),
                Arc::new(
                    exchange
                        .request
                        .take()
                        .unwrap_or_else(|| Request::get(&path)),
                ),
            )
        });
        let status = status
            .ok()
            .and_then(|status| u16::try_from(status).ok())
            .filter(|status| (100..=599).contains(status));
        let status = match (heap.set_native(binding, ()), status) {
            (Ok(()), Some(status)) => status,
            _ => {
                response = Response::new();
                500
            }
        };
        if unhandled {
            response = Response::new();
        }
        response.set_status(status);
        if !ignored {
            dsl::add_security_headers(&mut response);
        }
        (response, request)
    }
}
