//! Attribute macros for `ultrafast-jms`. Spring: a bean with `@JmsListener` methods.
//!
//! ```text
//! #[jms_listeners]
//! pub struct Orders { repo: Arc<Repo> }
//!
//! #[jms_listeners]
//! impl Orders {
//!     #[jms_listener(destination = "orders", concurrency = "1-4", ack = "auto")]
//!     async fn on_order(&self, #[payload] order: Order) -> Option<Receipt> { .. }
//! }
//! ```
//!
//! `#[jms_listener]` arguments: `destination` (required, `${...}` placeholders are resolved
//! against the Environment), `concurrency` (`"3"` or `"1-4"`), `ack` (`"auto"`, `"client"`,
//! `"manual"`), `selector`, `id`. Parameters: `#[payload]` (default), `#[header("name")]`.
//! Return values: `()` (no reply), `Option<T>`, `Result<T, E>` or any `serde` value; a reply
//! goes to the request's `JMSReplyTo` destination.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{
    Attribute, Expr, ExprLit, FnArg, GenericArgument, ImplItem, ImplItemFn, Item, ItemImpl,
    ItemStruct, Lit, Pat, PathArguments, ReturnType, Token, Type, TypeParamBound,
    punctuated::Punctuated,
};

fn jms_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-jms") {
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
            quote!(::#id::jms)
        }
        _ => quote!(::ultrafast_jms),
    }
}

fn attr_name(a: &Attribute) -> Option<String> {
    a.path().segments.last().map(|s| s.ident.to_string())
}

fn attr_tokens(a: &Attribute) -> TokenStream2 {
    match &a.meta {
        syn::Meta::List(l) => l.tokens.clone(),
        _ => TokenStream2::new(),
    }
}

fn first_string(tokens: TokenStream2) -> syn::Result<Option<String>> {
    if tokens.is_empty() {
        return Ok(None);
    }
    let args = syn::parse::Parser::parse2(Punctuated::<Expr, Token![,]>::parse_terminated, tokens)?;
    match args.first() {
        Some(Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        })) => Ok(Some(s.value())),
        Some(other) => Err(syn::Error::new(other.span(), "expected a string literal")),
        None => Ok(None),
    }
}

#[derive(Default)]
struct ListenerArgs {
    destination: Option<String>,
    concurrency: Option<String>,
    ack: Option<String>,
    selector: Option<String>,
    id: Option<String>,
}

fn parse_listener_args(tokens: TokenStream2) -> syn::Result<ListenerArgs> {
    let mut out = ListenerArgs::default();
    let metas = syn::parse::Parser::parse2(
        Punctuated::<syn::MetaNameValue, Token![,]>::parse_terminated,
        tokens,
    )?;
    for nv in metas {
        let key = nv
            .path
            .get_ident()
            .map(|i| i.to_string())
            .unwrap_or_default();
        let Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) = &nv.value
        else {
            return Err(syn::Error::new(
                nv.value.span(),
                "expected a string literal",
            ));
        };
        let v = Some(s.value());
        match key.as_str() {
            "destination" => out.destination = v,
            "concurrency" => out.concurrency = v,
            "ack" => out.ack = v,
            "selector" => out.selector = v,
            "id" => out.id = v,
            other => {
                return Err(syn::Error::new(
                    nv.path.span(),
                    format!("unknown #[jms_listener] argument `{other}`"),
                ));
            }
        }
    }
    Ok(out)
}

fn future_output(ty: &Type) -> Option<Type> {
    let Type::ImplTrait(i) = ty else { return None };
    for b in &i.bounds {
        if let TypeParamBound::Trait(t) = b {
            let seg = t.path.segments.last()?;
            if seg.ident != "Future" {
                continue;
            }
            let PathArguments::AngleBracketed(a) = &seg.arguments else {
                continue;
            };
            for g in &a.args {
                if let GenericArgument::AssocType(at) = g
                    && at.ident == "Output"
                {
                    return Some(at.ty.clone());
                }
            }
        }
    }
    None
}

fn is_result(ty: &Type) -> bool {
    matches!(ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Result"))
}

fn listener_struct(args: TokenStream2, s: ItemStruct) -> TokenStream2 {
    let j = jms_path();
    let sep = if args.is_empty() { quote!() } else { quote!(,) };
    quote! {
        #[#j::__private::component(#args #sep provides(dyn #j::JmsListenerBean), stereotype = "jms_listener_bean")]
        #s
    }
}

enum Source {
    Payload,
    Header(Option<String>),
}

fn parse_param(attrs: &mut Vec<Attribute>) -> syn::Result<Option<Source>> {
    let mut src = None;
    let mut err = None;
    attrs.retain(|a| match attr_name(a).as_deref() {
        Some("payload") => {
            src = Some(Source::Payload);
            false
        }
        Some("header") => {
            match first_string(attr_tokens(a)) {
                Ok(n) => src = Some(Source::Header(n)),
                Err(e) => err = Some(e),
            }
            false
        }
        _ => true,
    });
    match err {
        Some(e) => Err(e),
        None => Ok(src),
    }
}

fn listener_impl(mut imp: ItemImpl) -> syn::Result<TokenStream2> {
    let j = jms_path();
    let m = quote!(#j::__private::messaging);
    let h = quote!(#m::handler);
    let self_ty = (*imp.self_ty).clone();
    let mut endpoints = Vec::new();
    for item in imp.items.iter_mut() {
        let ImplItem::Fn(f) = item else { continue };
        let mut args = None;
        let mut err = None;
        f.attrs.retain(|a| {
            if attr_name(a).as_deref() == Some("jms_listener") {
                match parse_listener_args(attr_tokens(a)) {
                    Ok(v) => args = Some((v, a.span())),
                    Err(e) => err = Some(e),
                }
                return false;
            }
            true
        });
        if let Some(e) = err {
            return Err(e);
        }
        let Some((args, span)) = args else { continue };
        let Some(destination) = args.destination.clone() else {
            return Err(syn::Error::new(
                span,
                "#[jms_listener] requires `destination = \"...\"`",
            ));
        };
        endpoints.push(endpoint(f, &args, &destination, &m, &h, &j, &self_ty)?);
    }
    Ok(quote! {
        #imp
        impl #j::JmsListenerBean for #self_ty {
            fn jms_listener_endpoints(self: #j::__private::Arc<Self>) -> ::std::vec::Vec<#j::JmsListenerEndpoint> {
                ::std::vec![#(#endpoints),*]
            }
        }
    })
}

fn endpoint(
    f: &mut ImplItemFn,
    args: &ListenerArgs,
    destination: &str,
    m: &TokenStream2,
    h: &TokenStream2,
    j: &TokenStream2,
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
        let ty = &pt.ty;
        let var = format_ident!("__a{}", i);
        let expr = match src {
            Some(Source::Payload) => quote!(#h::resolve_payload::<#ty>(&__ctx)?),
            Some(Source::Header(n)) => {
                let n = n.unwrap_or(pname);
                quote!(<#ty as #h::FromHeaderArg>::from_header_arg(#n, #h::resolve_header(&__ctx, #n))?)
            }
            None => quote! {{
                #[allow(unused_imports)]
                use #h::{ArgViaMessage as _, ArgViaPayload as _};
                (&#h::ArgProbe::<#ty>::default()).resolve_arg(&__ctx)?
            }},
        };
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
    let id = args.id.clone().unwrap_or_else(|| name.clone());
    let opt = |v: &Option<String>| match v {
        Some(s) => quote!(::core::option::Option::Some(::std::string::String::from(#s))),
        None => quote!(::core::option::Option::None),
    };
    let (concurrency, ack, selector) =
        (opt(&args.concurrency), opt(&args.ack), opt(&args.selector));
    Ok(quote! {{
        let __this = #j::__private::Arc::clone(&self);
        #j::JmsListenerEndpoint {
            id: ::std::string::String::from(#id),
            method: #name,
            destination: ::std::string::String::from(#destination),
            concurrency: #concurrency,
            ack: #ack,
            selector: #selector,
            invoke: #j::__private::Arc::new(move |__ctx: #h::InvocationContext| {
                let __this = #j::__private::Arc::clone(&__this);
                #j::__private::Box::pin(async move {
                    let _ = &__this;
                    #(#lets)*
                    let __v = #call;
                    #unwrap
                    #[allow(unused_imports)]
                    use #h::{ReplyViaUnit as _, ReplyViaOption as _, ReplyViaValue as _};
                    ::core::result::Result::Ok((&&#h::ReplyProbe::of(&__v)).make_reply(__v))
                }) as #h::BoxFuture<_>
            }),
        }
    }})
}

/// Spring: a bean with `@JmsListener` methods. On the struct: registers the bean (arguments
/// go to `#[component]`). On the impl block: turns `#[jms_listener(...)]` methods into
/// listener endpoints.
#[proc_macro_attribute]
pub fn jms_listeners(args: TokenStream, item: TokenStream) -> TokenStream {
    let item: Item = match syn::parse(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error().into(),
    };
    let r = match item {
        Item::Struct(s) => Ok(listener_struct(args.into(), s)),
        Item::Impl(i) => listener_impl(i),
        other => Err(syn::Error::new(
            other.span(),
            "#[jms_listeners] applies to a struct and to its impl block",
        )),
    };
    r.unwrap_or_else(|e| e.to_compile_error()).into()
}

/// Spring: `@JmsListener`. Only valid inside a `#[jms_listeners]` impl block.
#[proc_macro_attribute]
pub fn jms_listener(_args: TokenStream, item: TokenStream) -> TokenStream {
    let item = TokenStream2::from(item);
    let e = syn::Error::new(
        proc_macro2::Span::call_site(),
        "#[jms_listener] is only valid inside a #[jms_listeners] impl block",
    )
    .to_compile_error();
    quote!(#e #item).into()
}
