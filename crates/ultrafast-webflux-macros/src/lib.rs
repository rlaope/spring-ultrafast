//! Attribute macros for `ultrafast-webflux`. Spring: `@RestController` with reactive handler
//! methods, `@RequestMapping` / `@GetMapping` / ..., `@PathVariable`, `@RequestParam`,
//! `@RequestHeader`, `@RequestBody`, `@ResponseStatus`.
//!
//! ```ignore
//! #[rest_controller]
//! #[request_mapping("/people")]
//! pub struct PersonController { repo: Arc<PersonRepository> }
//!
//! #[rest_controller]
//! impl PersonController {
//!     // Spring: Mono<Person>
//!     #[get_mapping("/{id}")]
//!     async fn one(&self, #[path_variable] id: u64) -> Result<Person, NotFound> { .. }
//!
//!     // Spring: Flux<Person> (JSON array, NDJSON or SSE by the Accept header)
//!     #[get_mapping]
//!     fn all(&self) -> impl Stream<Item = Person> + use<> { .. }
//!
//!     // Spring: Flux<ServerSentEvent<String>>
//!     #[get_mapping(path = "/events", produces = "text/event-stream")]
//!     fn events(&self) -> impl Stream<Item = ServerSentEvent<String>> + use<> { .. }
//! }
//! ```
//!
//! Return values: an `async fn` or a `-> impl Future<Output = T>` is awaited (Spring: `Mono`);
//! `Result<T, E>` raises `E` as a handler error; then `T` may be a `ServerResponse`,
//! `ResponseEntity`, `()`, a `Stream` of `ServerSentEvent`s, any other `Stream` of `serde`
//! values (Spring: `Flux`), or a `serde` value. A returned stream must not borrow `self`
//! (write `+ use<>` or return a `'static` stream), because it is written after the method
//! returns.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Attribute, Expr, ExprLit, FnArg, GenericArgument, ImplItem, ImplItemFn, Item, ItemImpl,
    ItemStruct, Lit, Pat, PathArguments, ReturnType, Token, Type, TypeParamBound,
};

/// Path to `ultrafast-webflux` from the calling crate.
fn webflux_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-webflux") {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            return quote!(::#id);
        }
        Ok(FoundCrate::Itself) => return quote!(::ultrafast_webflux),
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
            quote!(::#id::webflux)
        }
        _ => quote!(::ultrafast_webflux),
    }
}

fn attr_name(a: &Attribute) -> Option<String> {
    a.path().segments.last().map(|s| s.ident.to_string())
}

const MAPPINGS: &[(&str, Option<&str>)] = &[
    ("request_mapping", None),
    ("get_mapping", Some("GET")),
    ("post_mapping", Some("POST")),
    ("put_mapping", Some("PUT")),
    ("delete_mapping", Some("DELETE")),
    ("patch_mapping", Some("PATCH")),
];

#[derive(Default)]
struct MappingArgs {
    paths: Vec<String>,
    methods: Vec<String>,
    consumes: Vec<String>,
    produces: Vec<String>,
}

fn str_list(e: &Expr) -> syn::Result<Vec<String>> {
    match e {
        Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) => Ok(vec![s.value()]),
        Expr::Array(a) => a
            .elems
            .iter()
            .map(|x| str_list(x).map(|v| v[0].clone()))
            .collect(),
        other => Err(syn::Error::new(
            other.span(),
            "expected a string literal or an array of string literals",
        )),
    }
}

fn method_list(e: &Expr) -> syn::Result<Vec<String>> {
    let one = |e: &Expr| -> syn::Result<String> {
        let name = match e {
            Expr::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
            Expr::Lit(ExprLit {
                lit: Lit::Str(s), ..
            }) => Some(s.value()),
            _ => None,
        }
        .ok_or_else(|| syn::Error::new(e.span(), "expected an HTTP method such as GET"))?;
        let up = name.to_uppercase();
        match up.as_str() {
            "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "TRACE" => Ok(up),
            _ => Err(syn::Error::new(
                e.span(),
                format!("unknown HTTP method {name}"),
            )),
        }
    };
    match e {
        Expr::Array(a) => a.elems.iter().map(one).collect(),
        other => Ok(vec![one(other)?]),
    }
}

fn parse_mapping_args(
    tokens: TokenStream2,
    default_method: Option<&str>,
) -> syn::Result<MappingArgs> {
    let mut out = MappingArgs::default();
    if let Some(m) = default_method {
        out.methods.push(m.to_string());
    }
    if tokens.is_empty() {
        return Ok(out);
    }
    let args = syn::parse::Parser::parse2(Punctuated::<Expr, Token![,]>::parse_terminated, tokens)?;
    for a in args {
        match &a {
            Expr::Lit(_) | Expr::Array(_) => out.paths.extend(str_list(&a)?),
            Expr::Assign(assign) => {
                let key = match &*assign.left {
                    Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                    _ => None,
                }
                .ok_or_else(|| syn::Error::new(assign.left.span(), "expected a name"))?;
                let v = &*assign.right;
                match key.as_str() {
                    "path" | "value" => out.paths.extend(str_list(v)?),
                    "method" => out.methods = method_list(v)?,
                    "consumes" => out.consumes.extend(str_list(v)?),
                    "produces" => out.produces.extend(str_list(v)?),
                    "name" => {}
                    other => {
                        return Err(syn::Error::new(
                            assign.left.span(),
                            format!(
                                "unknown mapping attribute `{other}`; expected path, value, method, consumes, produces"
                            ),
                        ));
                    }
                }
            }
            other => {
                return Err(syn::Error::new(
                    other.span(),
                    "expected \"/path\" or name = value",
                ));
            }
        }
    }
    Ok(out)
}

fn status_expr(a: &Attribute, wf: &TokenStream2) -> syn::Result<TokenStream2> {
    let e: Expr = a.parse_args()?;
    let e = match e {
        Expr::Assign(x) => *x.right,
        other => other,
    };
    Ok(match &e {
        Expr::Lit(ExprLit {
            lit: Lit::Int(i), ..
        }) => {
            let v: u16 = i.base10_parse()?;
            quote!(#wf::web::HttpStatusCode::from(#v))
        }
        Expr::Path(p) => {
            let id = &p.path.segments.last().expect("path").ident;
            quote!(#wf::web::HttpStatusCode::from(#wf::web::HttpStatus::#id))
        }
        other => {
            return Err(syn::Error::new(
                other.span(),
                "expected a status like CREATED or 201",
            ));
        }
    })
}

// ---------------------------------------------------------------------------- struct attr

fn controller_struct(args: TokenStream2, mut s: ItemStruct) -> syn::Result<TokenStream2> {
    let wf = webflux_path();
    let mut type_path = String::new();
    let mut err: Option<syn::Error> = None;
    s.attrs.retain(|a| {
        if attr_name(a).as_deref() == Some("request_mapping") {
            let tokens = match &a.meta {
                syn::Meta::List(l) => l.tokens.clone(),
                _ => TokenStream2::new(),
            };
            match parse_mapping_args(tokens, None) {
                Ok(m) => type_path = m.paths.first().cloned().unwrap_or_default(),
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
        #[#wf::__private::component(#args #sep provides(dyn #wf::ReactiveController), stereotype = "reactive_controller")]
        #s
        impl #ident {
            #[doc(hidden)]
            pub fn __ultrafast_reactive_type_path() -> &'static str {
                #type_path
            }
        }
    })
}

// ------------------------------------------------------------------------------ parameters

enum Source {
    PathVariable,
    RequestParam,
    RequestHeader,
    RequestBody,
}

struct ParamSpec {
    source: Option<Source>,
    name: Option<String>,
    default: Option<String>,
    required: Option<bool>,
}

fn parse_param_attrs(attrs: &mut Vec<Attribute>) -> syn::Result<ParamSpec> {
    let mut spec = ParamSpec {
        source: None,
        name: None,
        default: None,
        required: None,
    };
    let mut err: Option<syn::Error> = None;
    attrs.retain(|a| {
        let src = match attr_name(a).as_deref() {
            Some("path_variable") => Source::PathVariable,
            Some("request_param") => Source::RequestParam,
            Some("request_header") => Source::RequestHeader,
            Some("request_body") => Source::RequestBody,
            _ => return true,
        };
        spec.source = Some(src);
        if let syn::Meta::List(l) = &a.meta {
            match syn::parse::Parser::parse2(
                Punctuated::<Expr, Token![,]>::parse_terminated,
                l.tokens.clone(),
            ) {
                Ok(list) => {
                    for e in list {
                        match &e {
                            Expr::Lit(ExprLit {
                                lit: Lit::Str(s), ..
                            }) => spec.name = Some(s.value()),
                            Expr::Assign(x) => {
                                let key = match &*x.left {
                                    Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                                    _ => None,
                                }
                                .unwrap_or_default();
                                match (key.as_str(), &*x.right) {
                                    (
                                        "name" | "value",
                                        Expr::Lit(ExprLit {
                                            lit: Lit::Str(s), ..
                                        }),
                                    ) => spec.name = Some(s.value()),
                                    (
                                        "default_value",
                                        Expr::Lit(ExprLit {
                                            lit: Lit::Str(s), ..
                                        }),
                                    ) => spec.default = Some(s.value()),
                                    (
                                        "required",
                                        Expr::Lit(ExprLit {
                                            lit: Lit::Bool(b), ..
                                        }),
                                    ) => spec.required = Some(b.value),
                                    _ => {
                                        err = Some(syn::Error::new(
                                            e.span(),
                                            "expected name = \"..\", default_value = \"..\" or required = bool",
                                        ))
                                    }
                                }
                            }
                            _ => {
                                err = Some(syn::Error::new(
                                    e.span(),
                                    "expected \"name\" or key = value",
                                ))
                            }
                        }
                    }
                }
                Err(e) => err = Some(e),
            }
        }
        false
    });
    match err {
        Some(e) => Err(e),
        None => Ok(spec),
    }
}

/// `Some(inner)` when `ty` is `Wrapper<inner>` with the given last segment name.
fn unwrap_generic<'a>(ty: &'a Type, wrapper: &str) -> Option<&'a Type> {
    let Type::Path(p) = ty else { return None };
    let seg = p.path.segments.last()?;
    if seg.ident != wrapper {
        return None;
    }
    let PathArguments::AngleBracketed(a) = &seg.arguments else {
        return None;
    };
    a.args.iter().find_map(|g| match g {
        GenericArgument::Type(t) => Some(t),
        _ => None,
    })
}

fn param_expr(spec: &ParamSpec, pname: &str, ty: &Type, wf: &TokenStream2) -> TokenStream2 {
    let c = quote!(#wf::controller);
    let name = spec.name.clone().unwrap_or_else(|| pname.to_string());
    let dflt = match &spec.default {
        Some(d) => quote!(::core::option::Option::Some(#d)),
        None => quote!(::core::option::Option::None),
    };
    let opt = unwrap_generic(ty, "Option");
    match &spec.source {
        Some(Source::PathVariable) => quote!(#c::path_variable::<#ty>(&__req, #name)?),
        Some(Source::RequestParam) | Some(Source::RequestHeader) => {
            let (req_fn, opt_fn) = if matches!(spec.source, Some(Source::RequestParam)) {
                (quote!(request_param), quote!(request_param_opt))
            } else {
                (quote!(request_header), quote!(request_header_opt))
            };
            if let Some(inner) = opt {
                quote!(#c::#opt_fn::<#inner>(&__req, #name, #dflt)?)
            } else if spec.required == Some(false) {
                quote!(#c::#opt_fn::<#ty>(&__req, #name, #dflt)?.unwrap_or_default())
            } else {
                quote!(#c::#req_fn::<#ty>(&__req, #name, #dflt)?)
            }
        }
        Some(Source::RequestBody) => quote!(#c::request_body::<#ty>(&__req).await?),
        None => quote!(<#ty as #c::FromServerRequest>::from_request(&__req)?),
    }
}

/// The type a handler produces after awaiting: `Some((output, true))` for `impl Future<Output
/// = X>`, `(declared, false)` otherwise.
fn future_output(ty: &Type) -> Option<Type> {
    let bounds = match ty {
        Type::ImplTrait(i) => &i.bounds,
        _ => return None,
    };
    for b in bounds {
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

struct Generated {
    handlers: Vec<TokenStream2>,
}

fn handler_method(
    f: &mut ImplItemFn,
    mapping: MappingArgs,
    status: Option<TokenStream2>,
    wf: &TokenStream2,
    self_ty: &Type,
) -> syn::Result<TokenStream2> {
    let mname = f.sig.ident.clone();
    let has_self = matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_)));
    let mut lets = Vec::new();
    let mut names = Vec::new();
    for (i, arg) in f.sig.inputs.iter_mut().enumerate() {
        let FnArg::Typed(pt) = arg else { continue };
        let spec = parse_param_attrs(&mut pt.attrs)?;
        let pname = match &*pt.pat {
            Pat::Ident(id) => id.ident.to_string(),
            _ => format!("arg{i}"),
        };
        let var = format_ident!("__a{}", i);
        let expr = param_expr(&spec, &pname, &pt.ty, wf);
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
                    return ::core::result::Result::Err(::core::convert::Into::<#wf::HandlerError>::into(e));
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
    let paths = &mapping.paths;
    let methods: Vec<TokenStream2> = mapping
        .methods
        .iter()
        .map(|m| {
            let id = format_ident!("{}", m);
            quote!(#wf::web::HttpMethod::#id)
        })
        .collect();
    let consumes = &mapping.consumes;
    let produces = &mapping.produces;
    let status = match status {
        Some(s) => quote!(::core::option::Option::Some(#s)),
        None => quote!(::core::option::Option::None),
    };
    Ok(quote! {{
        let __this = #wf::__private::Arc::clone(&self);
        #wf::controller::ReactiveHandlerMethod {
            name: #name,
            methods: ::std::vec![#(#methods),*],
            paths: ::std::vec![#(::std::string::String::from(#paths)),*],
            produces: ::std::vec![#(::std::string::String::from(#produces)),*],
            consumes: ::std::vec![#(::std::string::String::from(#consumes)),*],
            status: #status,
            handler: #wf::HandlerFunction::new(move |__req: #wf::ServerRequest| {
                let __this = #wf::__private::Arc::clone(&__this);
                async move {
                    let _ = &__this;
                    #(#lets)*
                    let __v = #call;
                    #unwrap
                    #[allow(unused_imports)]
                    use #wf::__private::{ReplyViaInto as _, ReplyViaSse as _, ReplyViaStream as _, ReplyViaSerialize as _};
                    (&&&#wf::__private::ReplyProbe::of(&__v)).reply(__v)
                }
            }),
        }
    }})
}

fn process_impl(imp: &mut ItemImpl, wf: &TokenStream2) -> syn::Result<Generated> {
    let self_ty = (*imp.self_ty).clone();
    let mut g = Generated {
        handlers: Vec::new(),
    };
    for item in imp.items.iter_mut() {
        let ImplItem::Fn(f) = item else { continue };
        let mut mapping: Option<MappingArgs> = None;
        let mut status: Option<TokenStream2> = None;
        let mut err: Option<syn::Error> = None;
        f.attrs.retain(|a| {
            let n = attr_name(a).unwrap_or_default();
            if let Some((_, m)) = MAPPINGS.iter().find(|(k, _)| *k == n) {
                let tokens = match &a.meta {
                    syn::Meta::List(l) => l.tokens.clone(),
                    _ => TokenStream2::new(),
                };
                match parse_mapping_args(tokens, *m) {
                    Ok(x) => mapping = Some(x),
                    Err(e) => err = Some(e),
                }
                return false;
            }
            if n == "response_status" {
                match status_expr(a, wf) {
                    Ok(s) => status = Some(s),
                    Err(e) => err = Some(e),
                }
                return false;
            }
            true
        });
        if let Some(e) = err {
            return Err(e);
        }
        if let Some(m) = mapping {
            g.handlers.push(handler_method(f, m, status, wf, &self_ty)?);
        }
    }
    Ok(g)
}

fn controller_impl(mut imp: ItemImpl) -> syn::Result<TokenStream2> {
    let wf = webflux_path();
    let g = process_impl(&mut imp, &wf)?;
    let self_ty = &imp.self_ty;
    let handlers = &g.handlers;
    Ok(quote! {
        #imp
        impl #wf::ReactiveController for #self_ty {
            fn type_path(&self) -> &'static str {
                Self::__ultrafast_reactive_type_path()
            }
            fn handler_methods(self: #wf::__private::Arc<Self>) -> ::std::vec::Vec<#wf::controller::ReactiveHandlerMethod> {
                ::std::vec![#(#handlers),*]
            }
        }
    })
}

/// Spring: `@RestController` for the reactive stack. On the struct: registers the bean
/// (arguments go to `#[component]`) and reads a type-level `#[request_mapping("/x")]` placed
/// below it. On the impl block: turns `#[get_mapping]`-style methods into routes whose return
/// values may be futures (Spring: `Mono`) and streams (Spring: `Flux`, server-sent events).
#[proc_macro_attribute]
pub fn rest_controller(args: TokenStream, item: TokenStream) -> TokenStream {
    let item: Item = match syn::parse(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error().into(),
    };
    let r = match item {
        Item::Struct(s) => controller_struct(args.into(), s),
        Item::Impl(i) => controller_impl(i),
        other => Err(syn::Error::new(
            other.span(),
            "#[rest_controller] applies to a struct and to its impl block",
        )),
    };
    r.unwrap_or_else(|e| e.to_compile_error()).into()
}

fn misplaced(name: &str, item: TokenStream) -> TokenStream {
    let item = TokenStream2::from(item);
    let msg = format!(
        "#[{name}] is only valid on a method of a #[rest_controller] impl block (or below \
         #[rest_controller] on the struct for #[request_mapping]); place the controller \
         attribute first"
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
    request_mapping: "Spring: `@RequestMapping` (paths, `method`, `consumes`, `produces`). Read by `#[rest_controller]`.",
    get_mapping: "Spring: `@GetMapping`. Read by `#[rest_controller]`.",
    post_mapping: "Spring: `@PostMapping`. Read by `#[rest_controller]`.",
    put_mapping: "Spring: `@PutMapping`. Read by `#[rest_controller]`.",
    delete_mapping: "Spring: `@DeleteMapping`. Read by `#[rest_controller]`.",
    patch_mapping: "Spring: `@PatchMapping`. Read by `#[rest_controller]`.",
    response_status: "Spring: `@ResponseStatus` on a handler method. Read by `#[rest_controller]`.",
}
