//! Attribute macros for `ultrafast-messaging`. Spring: `@Controller` classes with
//! `@MessageMapping`, `@SubscribeMapping`, `@SendTo`, `@SendToUser`, `@Payload`,
//! `@DestinationVariable` and `@Header`.
//!
//! ```text
//! #[message_controller]
//! #[message_mapping("/chat")]          // optional type-level prefix
//! pub struct ChatController { history: Arc<History> }
//!
//! #[message_controller]
//! impl ChatController {
//!     #[message_mapping("/room/{room}")]
//!     #[send_to("/topic/room/{room}")]
//!     async fn post(&self, #[destination_variable] room: String, #[payload] m: ChatMessage) -> ChatMessage { m }
//! }
//! ```
//!
//! Return values: `()` (no reply), `Option<T>` (`None`: no reply), `Result<T, E>` (`E` raised
//! as a handling error) or any `serde` value; `async fn` and `impl Future` are awaited.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Attribute, Expr, ExprLit, FnArg, GenericArgument, ImplItem, ImplItemFn, Item, ItemImpl,
    ItemStruct, Lit, Pat, PathArguments, ReturnType, Token, Type, TypeParamBound,
};

/// Path to `ultrafast-messaging` from the calling crate.
fn messaging_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-messaging") {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            return quote!(::#id);
        }
        Ok(FoundCrate::Itself) => return quote!(crate),
        Err(_) => {}
    }
    match crate_name("spring-ultrafast")
        .map(|found| match found {
            // proc-macro-crate normalizes both the package key and an underscore alias.
            // Cargo passes the [lib] name for the former and the alias for the latter.
            FoundCrate::Name(name)
                if name == "spring_ultrafast"
                    && !std::env::args_os()
                        .any(|arg| arg.to_string_lossy().starts_with("spring_ultrafast=")) =>
            {
                FoundCrate::Name("ultrafast".into())
            }
            found => found,
        })
        .or_else(|_| crate_name("ultrafast"))
    {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            quote!(::#id::messaging)
        }
        _ => quote!(::ultrafast_messaging),
    }
}

fn attr_name(a: &Attribute) -> Option<String> {
    a.path().segments.last().map(|s| s.ident.to_string())
}

fn str_list(tokens: TokenStream2) -> syn::Result<Vec<String>> {
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let args = syn::parse::Parser::parse2(Punctuated::<Expr, Token![,]>::parse_terminated, tokens)?;
    let mut out = Vec::new();
    for a in args {
        match &a {
            Expr::Lit(ExprLit {
                lit: Lit::Str(s), ..
            }) => out.push(s.value()),
            Expr::Array(arr) => {
                for e in &arr.elems {
                    match e {
                        Expr::Lit(ExprLit {
                            lit: Lit::Str(s), ..
                        }) => out.push(s.value()),
                        other => {
                            return Err(syn::Error::new(other.span(), "expected a string literal"));
                        }
                    }
                }
            }
            other => {
                return Err(syn::Error::new(
                    other.span(),
                    "expected a string literal or an array of string literals",
                ));
            }
        }
    }
    Ok(out)
}

fn attr_tokens(a: &Attribute) -> TokenStream2 {
    match &a.meta {
        syn::Meta::List(l) => l.tokens.clone(),
        _ => TokenStream2::new(),
    }
}

// ---------------------------------------------------------------------------- struct attr

fn controller_struct(args: TokenStream2, mut s: ItemStruct) -> syn::Result<TokenStream2> {
    let m = messaging_path();
    let mut type_patterns = Vec::new();
    let mut err = None;
    s.attrs.retain(|a| {
        if attr_name(a).as_deref() == Some("message_mapping") {
            match str_list(attr_tokens(a)) {
                Ok(p) => type_patterns = p,
                Err(e) => err = Some(e),
            }
            return false;
        }
        true
    });
    if let Some(e) = err {
        return Err(e);
    }
    let ident = &s.ident;
    let sep = if args.is_empty() { quote!() } else { quote!(,) };
    Ok(quote! {
        #[#m::__private::component(#args #sep provides(dyn #m::MessageController), stereotype = "message_controller")]
        #s
        impl #ident {
            #[doc(hidden)]
            pub fn __ultrafast_message_type_patterns() -> ::std::vec::Vec<::std::string::String> {
                ::std::vec![#(::std::string::String::from(#type_patterns)),*]
            }
        }
    })
}

// ------------------------------------------------------------------------------ parameters

enum Source {
    Payload,
    DestinationVariable(Option<String>),
    Header(Option<String>),
}

fn parse_param(attrs: &mut Vec<Attribute>) -> syn::Result<Option<Source>> {
    let mut src = None;
    let mut err = None;
    attrs.retain(|a| {
        let name = match attr_name(a).as_deref() {
            Some(n @ ("payload" | "destination_variable" | "header")) => n.to_string(),
            _ => return true,
        };
        let first = match str_list(attr_tokens(a)) {
            Ok(v) => v.into_iter().next(),
            Err(e) => {
                err = Some(e);
                None
            }
        };
        src = Some(match name.as_str() {
            "payload" => Source::Payload,
            "destination_variable" => Source::DestinationVariable(first),
            _ => Source::Header(first),
        });
        false
    });
    match err {
        Some(e) => Err(e),
        None => Ok(src),
    }
}

fn param_expr(src: &Option<Source>, pname: &str, ty: &Type, m: &TokenStream2) -> TokenStream2 {
    let h = quote!(#m::handler);
    match src {
        Some(Source::Payload) => quote!(#h::resolve_payload::<#ty>(&__ctx)?),
        Some(Source::DestinationVariable(n)) => {
            let n = n.clone().unwrap_or_else(|| pname.to_string());
            quote!(#h::resolve_destination_variable::<#ty>(&__ctx, #n)?)
        }
        Some(Source::Header(n)) => {
            let n = n.clone().unwrap_or_else(|| pname.to_string());
            quote!(<#ty as #h::FromHeaderArg>::from_header_arg(#n, #h::resolve_header(&__ctx, #n))?)
        }
        None => quote! {{
            #[allow(unused_imports)]
            use #h::{ArgViaMessage as _, ArgViaPayload as _};
            (&#h::ArgProbe::<#ty>::default()).resolve_arg(&__ctx)?
        }},
    }
}

fn future_output(ty: &Type) -> Option<Type> {
    let Type::ImplTrait(i) = ty else { return None };
    for b in &i.bounds {
        if let TypeParamBound::Trait(t) = b {
            let seg = t.path.segments.last()?;
            if seg.ident == "Future"
                && let PathArguments::AngleBracketed(a) = &seg.arguments
            {
                for g in &a.args {
                    if let GenericArgument::AssocType(at) = g
                        && at.ident == "Output"
                    {
                        return Some(at.ty.clone());
                    }
                }
            }
        }
    }
    None
}

fn is_result(ty: &Type) -> bool {
    matches!(ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Result"))
}

struct Mapping {
    subscribe: bool,
    patterns: Vec<String>,
}

fn handler_method(
    f: &mut ImplItemFn,
    mapping: Mapping,
    reply: TokenStream2,
    m: &TokenStream2,
    self_ty: &Type,
) -> syn::Result<TokenStream2> {
    let mname = f.sig.ident.clone();
    let has_self = matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_)));
    let mut lets = Vec::new();
    let mut names = Vec::new();
    for (i, arg) in f.sig.inputs.iter_mut().enumerate() {
        let FnArg::Typed(pt) = arg else { continue };
        let src = parse_param(&mut pt.attrs)?;
        let pname = match &*pt.pat {
            Pat::Ident(id) => id.ident.to_string(),
            _ => format!("arg{i}"),
        };
        let var = format_ident!("__a{}", i);
        let expr = param_expr(&src, &pname, &pt.ty, m);
        lets.push(quote!(let #var = #expr;));
        names.push(var);
    }
    let call = if has_self {
        quote!(__this.#mname(#(#names),*))
    } else {
        quote!(<#self_ty>::#mname(#(#names),*))
    };
    let declared: Option<Type> = match &f.sig.output {
        ReturnType::Default => None,
        ReturnType::Type(_, t) => Some((**t).clone()),
    };
    let (awaited, produced) = if f.sig.asyncness.is_some() {
        (true, declared)
    } else if let Some(out) = declared.as_ref().and_then(future_output) {
        (true, Some(out))
    } else {
        (false, declared)
    };
    let call = if awaited { quote!(#call.await) } else { call };
    let unwrap = if produced.as_ref().is_some_and(is_result) {
        quote! {
            let __v = match __v {
                ::core::result::Result::Ok(v) => v,
                ::core::result::Result::Err(e) => {
                    return ::core::result::Result::Err(#m::MessagingException::MessageHandling(::std::string::ToString::to_string(&e)));
                }
            };
        }
    } else {
        quote!()
    };
    let name = format!(
        "{}::{}",
        quote!(#self_ty).to_string().replace(' ', ""),
        mname
    );
    let kind = if mapping.subscribe {
        quote!(#m::handler::MappingKind::Subscribe)
    } else {
        quote!(#m::handler::MappingKind::Message)
    };
    let patterns = &mapping.patterns;
    Ok(quote! {{
        let __this = #m::__private::Arc::clone(&self);
        #m::handler::MessageHandlerMethod {
            name: #name,
            kind: #kind,
            patterns: ::std::vec![#(::std::string::String::from(#patterns)),*],
            reply: #reply,
            invoke: #m::__private::Arc::new(move |__ctx: #m::handler::InvocationContext| {
                let __this = #m::__private::Arc::clone(&__this);
                #m::__private::Box::pin(async move {
                    let _ = &__this;
                    #(#lets)*
                    let __v = #call;
                    #unwrap
                    #[allow(unused_imports)]
                    use #m::handler::{ReplyViaUnit as _, ReplyViaOption as _, ReplyViaValue as _};
                    ::core::result::Result::Ok((&&#m::handler::ReplyProbe::of(&__v)).make_reply(__v))
                }) as #m::handler::BoxFuture<_>
            }),
        }
    }})
}

fn controller_impl(mut imp: ItemImpl) -> syn::Result<TokenStream2> {
    let m = messaging_path();
    let self_ty = (*imp.self_ty).clone();
    let mut handlers = Vec::new();
    for item in imp.items.iter_mut() {
        let ImplItem::Fn(f) = item else { continue };
        let mut mapping = None;
        let mut reply = quote!(#m::handler::ReplyTarget::Default);
        let mut err = None;
        f.attrs.retain(|a| {
            let n = attr_name(a).unwrap_or_default();
            match n.as_str() {
                "message_mapping" | "subscribe_mapping" => {
                    match str_list(attr_tokens(a)) {
                        Ok(p) => {
                            mapping = Some(Mapping {
                                subscribe: n == "subscribe_mapping",
                                patterns: p,
                            })
                        }
                        Err(e) => err = Some(e),
                    }
                    false
                }
                "send_to" | "send_to_user" => {
                    match str_list(attr_tokens(a)) {
                        Ok(p) => {
                            reply = if n == "send_to" {
                                quote!(#m::handler::ReplyTarget::SendTo(::std::vec![#(::std::string::String::from(#p)),*]))
                            } else {
                                quote!(#m::handler::ReplyTarget::SendToUser(::std::vec![#(::std::string::String::from(#p)),*]))
                            }
                        }
                        Err(e) => err = Some(e),
                    }
                    false
                }
                _ => true,
            }
        });
        if let Some(e) = err {
            return Err(e);
        }
        if let Some(mp) = mapping {
            handlers.push(handler_method(f, mp, reply, &m, &self_ty)?);
        }
    }
    Ok(quote! {
        #imp
        impl #m::MessageController for #self_ty {
            fn type_patterns(&self) -> ::std::vec::Vec<::std::string::String> {
                Self::__ultrafast_message_type_patterns()
            }
            fn message_handler_methods(self: #m::__private::Arc<Self>) -> ::std::vec::Vec<#m::handler::MessageHandlerMethod> {
                ::std::vec![#(#handlers),*]
            }
        }
    })
}

/// Spring: a `@Controller` with `@MessageMapping` methods. On the struct: registers the bean
/// (arguments go to `#[component]`) and reads a type-level `#[message_mapping("/x")]` placed
/// below it. On the impl block: turns `#[message_mapping]` / `#[subscribe_mapping]` methods
/// into handler methods.
#[proc_macro_attribute]
pub fn message_controller(args: TokenStream, item: TokenStream) -> TokenStream {
    let item: Item = match syn::parse(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error().into(),
    };
    let r = match item {
        Item::Struct(s) => controller_struct(args.into(), s),
        Item::Impl(i) => controller_impl(i),
        other => Err(syn::Error::new(
            other.span(),
            "#[message_controller] applies to a struct and to its impl block",
        )),
    };
    r.unwrap_or_else(|e| e.to_compile_error()).into()
}

fn misplaced(name: &str, item: TokenStream) -> TokenStream {
    let item = TokenStream2::from(item);
    let msg = format!(
        "#[{name}] is only valid inside a #[message_controller] impl block (or below \
         #[message_controller] on the struct for a type-level #[message_mapping])"
    );
    let e = syn::Error::new(proc_macro2::Span::call_site(), msg).to_compile_error();
    quote!(#e #item).into()
}

macro_rules! method_attr {
    ($($name:ident: $doc:literal),* $(,)?) => {$(
        #[doc = $doc]
        #[proc_macro_attribute]
        pub fn $name(_args: TokenStream, item: TokenStream) -> TokenStream {
            misplaced(stringify!($name), item)
        }
    )*};
}

method_attr! {
    message_mapping: "Spring: `@MessageMapping(destinations)`. Read by `#[message_controller]`.",
    subscribe_mapping: "Spring: `@SubscribeMapping(destinations)`. Read by `#[message_controller]`.",
    send_to: "Spring: `@SendTo(destinations)`. Read by `#[message_controller]`.",
    send_to_user: "Spring: `@SendToUser(destinations)`. Read by `#[message_controller]`.",
}

macro_rules! param_attr {
    ($($name:ident: $doc:literal),* $(,)?) => {$(
        #[doc = $doc]
        #[proc_macro_attribute]
        pub fn $name(_args: TokenStream, _item: TokenStream) -> TokenStream {
            let e = syn::Error::new(
                proc_macro2::Span::call_site(),
                concat!("#[", stringify!($name), "] is only valid on a parameter of a #[message_mapping] method"),
            );
            e.to_compile_error().into()
        }
    )*};
}

param_attr! {
    payload: "Spring: `@Payload`: the converted message payload. Read by `#[message_controller]`.",
    destination_variable: "Spring: `@DestinationVariable(name)`. Read by `#[message_controller]`.",
    header: "Spring: `@Header(name)`: a native or message header. Read by `#[message_controller]`.",
}

// ------------------------------------------------------------------------------ #[websocket]

/// Path to `ultrafast-websocket` from the calling crate.
fn websocket_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-websocket") {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            return quote!(::#id);
        }
        Ok(FoundCrate::Itself) => return quote!(crate),
        Err(_) => {}
    }
    match crate_name("spring-ultrafast")
        .map(|found| match found {
            // proc-macro-crate normalizes both the package key and an underscore alias.
            // Cargo passes the [lib] name for the former and the alias for the latter.
            FoundCrate::Name(name)
                if name == "spring_ultrafast"
                    && !std::env::args_os()
                        .any(|arg| arg.to_string_lossy().starts_with("spring_ultrafast=")) =>
            {
                FoundCrate::Name("ultrafast".into())
            }
            found => found,
        })
        .or_else(|_| crate_name("ultrafast"))
    {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            quote!(::#id::websocket)
        }
        _ => quote!(::ultrafast_websocket),
    }
}

/// Spring: a `WebSocketHandler` registered with `registry.addHandler(handler, "/ws")`.
/// `#[websocket("/ws")]` (several paths allowed, plus `allowed_origins("https://a.example")`
/// and `allowed_origin_patterns("https://*.example")`) on a struct that implements
/// `WebSocketHandler` registers it as a bean and maps it on the web server's port.
#[proc_macro_attribute]
pub fn websocket(args: TokenStream, item: TokenStream) -> TokenStream {
    websocket_impl(args.into(), item.into())
        .unwrap_or_else(|e| e.to_compile_error())
        .into()
}

fn websocket_impl(args: TokenStream2, item: TokenStream2) -> syn::Result<TokenStream2> {
    let s: ItemStruct = syn::parse2(item)?;
    let ws = websocket_path();
    let exprs = syn::parse::Parser::parse2(Punctuated::<Expr, Token![,]>::parse_terminated, args)?;
    let mut paths = Vec::new();
    let mut origins = Vec::new();
    let mut patterns = Vec::new();
    for e in exprs {
        match e {
            Expr::Lit(ExprLit {
                lit: Lit::Str(l), ..
            }) => paths.push(l.value()),
            Expr::Call(c) => {
                let name = match &*c.func {
                    Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                    _ => None,
                };
                let mut vals = Vec::new();
                for a in &c.args {
                    match a {
                        Expr::Lit(ExprLit {
                            lit: Lit::Str(l), ..
                        }) => vals.push(l.value()),
                        other => {
                            return Err(syn::Error::new(other.span(), "expected a string literal"));
                        }
                    }
                }
                match name.as_deref() {
                    Some("allowed_origins") => origins = vals,
                    Some("allowed_origin_patterns") => patterns = vals,
                    _ => {
                        return Err(syn::Error::new(
                            c.span(),
                            "expected allowed_origins(..) or allowed_origin_patterns(..)",
                        ));
                    }
                }
            }
            other => {
                return Err(syn::Error::new(
                    other.span(),
                    "expected a path string, allowed_origins(..) or allowed_origin_patterns(..)",
                ));
            }
        }
    }
    if paths.is_empty() {
        return Err(syn::Error::new(
            s.ident.span(),
            "#[websocket] needs at least one path, e.g. #[websocket(\"/ws\")]",
        ));
    }
    let ident = &s.ident;
    Ok(quote! {
        #[#ws::__private::component(provides(dyn #ws::WebSocketEndpoint))]
        #s
        impl #ws::WebSocketEndpoint for #ident {
            fn paths(&self) -> ::std::vec::Vec<::std::string::String> {
                ::std::vec![#(::std::string::String::from(#paths)),*]
            }
            fn allowed_origins(&self) -> ::std::vec::Vec<::std::string::String> {
                ::std::vec![#(::std::string::String::from(#origins)),*]
            }
            fn allowed_origin_patterns(&self) -> ::std::vec::Vec<::std::string::String> {
                ::std::vec![#(::std::string::String::from(#patterns)),*]
            }
            fn handler(self: #ws::__private::Arc<Self>) -> #ws::__private::Arc<dyn #ws::WebSocketHandler> {
                self
            }
        }
    })
}
