//! Attribute macros for `ultrafast-webmvc`. Spring: `@RestController`, `@Controller`,
//! `@RequestMapping` / `@GetMapping` / ..., `@PathVariable`, `@RequestParam`, `@RequestHeader`,
//! `@CookieValue`, `@RequestBody`, `@Valid`, `@ResponseStatus`, `@ExceptionHandler`,
//! `@ControllerAdvice` / `@RestControllerAdvice`.
//!
//! ```ignore
//! #[rest_controller]
//! #[request_mapping("/users")]
//! pub struct UserController { users: Arc<UserService> }
//!
//! #[rest_controller]
//! impl UserController {
//!     #[get_mapping("/{id}")]
//!     async fn get(&self, #[path_variable] id: i64) -> Result<User, UserNotFound> { .. }
//!
//!     #[post_mapping]
//!     #[response_status(CREATED)]
//!     async fn create(&self, #[valid] #[request_body] body: NewUser) -> User { .. }
//!
//!     #[exception_handler]
//!     fn not_found(&self, e: &UserNotFound) -> ProblemDetail { .. }
//! }
//! ```
//!
//! The struct attribute registers the bean (through `ultrafast-macros`' `#[component]`); the
//! impl attribute generates the `Controller` / `ExceptionHandlers` implementations. Only this
//! crate's attributes are removed from the methods: any other attribute (for example
//! `#[transactional]` from `ultrafast-tx`) stays on the method and wraps its body as usual,
//! and the generated handler calls the method through it.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Attribute, Expr, ExprLit, FnArg, GenericArgument, ImplItem, ImplItemFn, Item, ItemImpl,
    ItemStruct, Lit, Pat, PathArguments, ReturnType, Token, Type,
};

/// Path to `ultrafast-webmvc` from the calling crate.
fn webmvc_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-webmvc") {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            return quote!(::#id);
        }
        Ok(FoundCrate::Itself) => return quote!(::ultrafast_webmvc),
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
            quote!(::#id::webmvc)
        }
        _ => quote!(::ultrafast_webmvc),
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

// ------------------------------------------------------------------------ mapping arguments

#[derive(Default)]
struct MappingArgs {
    paths: Vec<String>,
    methods: Vec<TokenStream2>,
    params: Vec<String>,
    headers: Vec<String>,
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

fn method_list(e: &Expr, wm: &TokenStream2) -> syn::Result<Vec<TokenStream2>> {
    let one = |e: &Expr| -> syn::Result<TokenStream2> {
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
            "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "TRACE" => {
                let id = format_ident!("{}", up);
                Ok(quote!(#wm::web::HttpMethod::#id))
            }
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
    wm: &TokenStream2,
) -> syn::Result<MappingArgs> {
    let mut out = MappingArgs::default();
    if let Some(m) = default_method {
        let id = format_ident!("{}", m);
        out.methods.push(quote!(#wm::web::HttpMethod::#id));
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
                    "method" => out.methods = method_list(v, wm)?,
                    "params" => out.params.extend(str_list(v)?),
                    "headers" => out.headers.extend(str_list(v)?),
                    "consumes" => out.consumes.extend(str_list(v)?),
                    "produces" => out.produces.extend(str_list(v)?),
                    "name" => {}
                    other => {
                        return Err(syn::Error::new(
                            assign.left.span(),
                            format!(
                                "unknown mapping attribute `{other}`; expected path, value, method, params, headers, consumes, produces"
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

fn mapping_info(m: &MappingArgs, wm: &TokenStream2, body_required: Option<bool>) -> TokenStream2 {
    let (paths, params, headers, consumes, produces) =
        (&m.paths, &m.params, &m.headers, &m.consumes, &m.produces);
    let methods = &m.methods;
    let body = body_required.map(|b| quote!(.body_required(#b)));
    quote! {
        #wm::RequestMappingInfo::paths(&[#(#paths),*])
            .methods(&[#(#methods),*])
            .params(&[#(#params),*])
            .headers(&[#(#headers),*])
            .consumes(&[#(#consumes),*])
            .produces(&[#(#produces),*])
            #body
    }
}

fn status_expr(a: &Attribute, wm: &TokenStream2) -> syn::Result<TokenStream2> {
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
            quote!(#wm::web::HttpStatusCode::from(#v))
        }
        Expr::Path(p) => {
            let id = &p.path.segments.last().expect("path").ident;
            quote!(#wm::web::HttpStatusCode::from(#wm::web::HttpStatus::#id))
        }
        other => {
            return Err(syn::Error::new(
                other.span(),
                "expected a status like CREATED or 201",
            ));
        }
    })
}

// ---------------------------------------------------------------------------- struct attrs

fn controller_struct(
    stereotype: &str,
    provides: TokenStream2,
    args: TokenStream2,
    mut s: ItemStruct,
) -> syn::Result<TokenStream2> {
    let wm = webmvc_path();
    let mut type_mapping: Option<MappingArgs> = None;
    let mut err: Option<syn::Error> = None;
    s.attrs.retain(|a| {
        if attr_name(a).as_deref() == Some("request_mapping") {
            let tokens = match &a.meta {
                syn::Meta::List(l) => l.tokens.clone(),
                _ => TokenStream2::new(),
            };
            match parse_mapping_args(tokens, None, &wm) {
                Ok(m) => type_mapping = Some(m),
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
    let type_fn = match &type_mapping {
        Some(m) => {
            let info = mapping_info(m, &wm, None);
            let name = ident.to_string();
            quote! {
                #info.build().unwrap_or_else(|e| ::core::panic!("invalid #[request_mapping] on {}: {}", #name, e))
            }
        }
        None => quote!(#wm::RequestMappingInfo::default()),
    };
    Ok(quote! {
        #[#wm::__private::component(#args #sep provides(#provides), stereotype = #stereotype)]
        #s
        impl #ident {
            #[doc(hidden)]
            pub fn __ultrafast_type_mapping() -> #wm::RequestMappingInfo {
                #type_fn
            }
        }
    })
}

// ------------------------------------------------------------------------------ parameters

enum Source {
    PathVariable,
    RequestParam,
    RequestHeader,
    CookieValue,
    RequestBody,
}

struct ParamSpec {
    source: Option<Source>,
    name: Option<String>,
    default: Option<String>,
    required: Option<bool>,
    valid: bool,
}

fn parse_param_attrs(attrs: &mut Vec<Attribute>) -> syn::Result<ParamSpec> {
    let mut spec = ParamSpec {
        source: None,
        name: None,
        default: None,
        required: None,
        valid: false,
    };
    let mut err: Option<syn::Error> = None;
    attrs.retain(|a| {
        let n = attr_name(a).unwrap_or_default();
        let src = match n.as_str() {
            "path_variable" => Source::PathVariable,
            "request_param" => Source::RequestParam,
            "request_header" => Source::RequestHeader,
            "cookie_value" => Source::CookieValue,
            "request_body" => Source::RequestBody,
            "valid" | "validated" => {
                spec.valid = true;
                return false;
            }
            _ => return true,
        };
        spec.source = Some(src);
        if let syn::Meta::List(l) = &a.meta {
            let parsed = syn::parse::Parser::parse2(Punctuated::<Expr, Token![,]>::parse_terminated, l.tokens.clone());
            match parsed {
                Ok(list) => {
                    for e in list {
                        let r: syn::Result<()> = (|| {
                            match &e {
                                Expr::Lit(ExprLit { lit: Lit::Str(s), .. }) => spec.name = Some(s.value()),
                                Expr::Assign(x) => {
                                    let key = match &*x.left {
                                        Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                                        _ => None,
                                    }
                                    .unwrap_or_default();
                                    match (key.as_str(), &*x.right) {
                                        ("name" | "value", Expr::Lit(ExprLit { lit: Lit::Str(s), .. })) => spec.name = Some(s.value()),
                                        ("default_value", Expr::Lit(ExprLit { lit: Lit::Str(s), .. })) => spec.default = Some(s.value()),
                                        ("required", Expr::Lit(ExprLit { lit: Lit::Bool(b), .. })) => spec.required = Some(b.value),
                                        _ => return Err(syn::Error::new(e.span(), "expected name = \"..\", default_value = \"..\" or required = bool")),
                                    }
                                }
                                _ => return Err(syn::Error::new(e.span(), "expected \"name\" or key = value")),
                            }
                            Ok(())
                        })();
                        if let Err(x) = r {
                            err = Some(x);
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
    match a.args.first()? {
        GenericArgument::Type(t) => Some(t),
        _ => None,
    }
}

fn last_ident(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        Type::Reference(r) => last_ident(&r.elem),
        _ => None,
    }
}

/// The expression that resolves one handler argument from `__inv`.
fn param_expr(spec: &ParamSpec, pname: &str, ty: &Type, wm: &TokenStream2) -> TokenStream2 {
    let name = spec.name.clone().unwrap_or_else(|| pname.to_string());
    let default = match &spec.default {
        Some(d) => quote!(::core::option::Option::Some(#d)),
        None => quote!(::core::option::Option::None),
    };
    let opt_inner = unwrap_generic(ty, "Option");
    let optional = opt_inner.is_some() || spec.required == Some(false);
    let a = quote!(#wm::args);
    match &spec.source {
        Some(Source::RequestBody) => {
            let inner = opt_inner.unwrap_or(ty);
            if optional {
                let v = quote!(#a::request_body::<#inner>(&__inv, false)?);
                if opt_inner.is_some() {
                    v
                } else {
                    quote!(#v.unwrap_or_default())
                }
            } else {
                quote! {
                    match #a::request_body::<#inner>(&__inv, true)? {
                        ::core::option::Option::Some(v) => v,
                        ::core::option::Option::None => {
                            return ::core::result::Result::Err(#wm::MvcError::NotReadable(
                                "Required request body is missing".into()).into());
                        }
                    }
                }
            }
        }
        Some(src) => {
            let (req_fn, opt_fn, with_default) = match src {
                Source::PathVariable => (quote!(path_variable), quote!(path_variable_opt), false),
                Source::RequestParam => (quote!(request_param), quote!(request_param_opt), true),
                Source::RequestHeader => (quote!(request_header), quote!(request_header_opt), true),
                Source::CookieValue => (quote!(cookie_value), quote!(cookie_value_opt), true),
                Source::RequestBody => unreachable!(),
            };
            let dflt = if with_default {
                quote!(, #default)
            } else {
                quote!()
            };
            if let (Source::RequestParam, Some(inner)) = (src, unwrap_generic(ty, "Vec")) {
                let required = spec.required.unwrap_or(spec.default.is_none());
                quote!(#a::request_param_vec::<#inner>(&__inv, #name, #required)?)
            } else if let Some(inner) = opt_inner {
                quote!(#a::#opt_fn::<#inner>(&__inv, #name #dflt)?)
            } else if optional && spec.default.is_none() {
                quote!(#a::#opt_fn::<#ty>(&__inv, #name #dflt)?.unwrap_or_default())
            } else {
                quote!(#a::#req_fn::<#ty>(&__inv, #name #dflt)?)
            }
        }
        None => {
            if let Type::Reference(r) = ty
                && last_ident(&r.elem).as_deref() == Some("Request")
            {
                return quote!(&*__inv.request);
            }
            quote!(<#ty as #a::FromRequest>::from_request(&__inv)?)
        }
    }
}

// ------------------------------------------------------------------------ return conversion

fn conversion(
    ret: &ReturnType,
    value: TokenStream2,
    wm: &TokenStream2,
    view_strings: bool,
) -> TokenStream2 {
    let probe = |v: TokenStream2| -> TokenStream2 {
        quote! {{
            #[allow(unused_imports)]
            use #wm::__private::{ReplyViaInto as _, ReplyViaSerialize as _};
            let __v = #v;
            (&&#wm::__private::ReplyProbe::of(&__v)).reply(__v)
        }}
    };
    let ty = match ret {
        ReturnType::Default => {
            return quote!({ let _ = #value; ::core::result::Result::Ok(#wm::Reply::empty()) });
        }
        ReturnType::Type(_, t) => &**t,
    };
    let is_text = |t: &Type| matches!(last_ident(t).as_deref(), Some("String" | "str"));
    let wrap_view = |t: &Type, v: TokenStream2| -> TokenStream2 {
        if view_strings && is_text(t) {
            quote!(#wm::ModelAndView::new(&#v))
        } else {
            v
        }
    };
    if last_ident(ty).as_deref() == Some("Result") {
        let ok_ty = unwrap_generic(ty, "Result")
            .cloned()
            .unwrap_or_else(|| ty.clone());
        let ok = probe(wrap_view(&ok_ty, quote!(__ok)));
        quote! {
            match #value {
                ::core::result::Result::Ok(__ok) => #ok,
                ::core::result::Result::Err(__e) => ::core::result::Result::Err(
                    ::core::convert::Into::<#wm::HandlerError>::into(__e)),
            }
        }
    } else {
        probe(wrap_view(ty, value))
    }
}

// ------------------------------------------------------------------------------ impl attrs

struct Generated {
    handlers: Vec<TokenStream2>,
    exception_handlers: Vec<TokenStream2>,
    needs_component: bool,
}

fn has_receiver(f: &ImplItemFn) -> bool {
    matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_)))
}

fn handler_method(
    f: &mut ImplItemFn,
    mapping: MappingArgs,
    status: Option<TokenStream2>,
    view_strings: bool,
    type_name: &str,
    wm: &TokenStream2,
) -> syn::Result<TokenStream2> {
    let mname = &f.sig.ident;
    let display = format!("{type_name}::{mname}");
    let mut lets = Vec::new();
    let mut names = Vec::new();
    let mut body_required: Option<bool> = None;
    for (i, input) in f.sig.inputs.iter_mut().enumerate() {
        let FnArg::Typed(pt) = input else { continue };
        let spec = parse_param_attrs(&mut pt.attrs)?;
        let pname = match &*pt.pat {
            Pat::Ident(pi) => pi.ident.to_string(),
            _ => format!("arg{i}"),
        };
        if matches!(spec.source, Some(Source::RequestBody)) {
            body_required =
                Some(!(spec.required == Some(false) || unwrap_generic(&pt.ty, "Option").is_some()));
        }
        let var = format_ident!("__a{}", i);
        let expr = param_expr(&spec, &pname, &pt.ty, wm);
        let validate = if spec.valid {
            if unwrap_generic(&pt.ty, "Option").is_some() {
                quote!(#wm::args::validate_opt(&#var)?;)
            } else {
                quote!(#wm::args::validate(&#var)?;)
            }
        } else {
            quote!()
        };
        lets.push(quote!(let #var = #expr; #validate));
        names.push(var);
    }
    let call = if has_receiver(f) {
        quote!(__this.#mname(#(#names),*))
    } else {
        quote!(Self::#mname(#(#names),*))
    };
    let call = if f.sig.asyncness.is_some() {
        quote!(#call.await)
    } else {
        call
    };
    let conv = conversion(&f.sig.output, call, wm, view_strings);
    let info = mapping_info(&mapping, wm, body_required);
    let status = match status {
        Some(s) => quote!(::core::option::Option::Some(#s)),
        None => quote!(::core::option::Option::None),
    };
    Ok(quote! {{
        let __this = #wm::__private::Arc::clone(&self);
        #wm::HandlerMethod {
            name: ::std::string::String::from(#display),
            mapping: #info.build().unwrap_or_else(|e| ::core::panic!("invalid mapping on {}: {}", #display, e)),
            response_status: #status,
            invoke: #wm::__private::Arc::new(move |__inv: #wm::Invocation| -> #wm::HandlerFuture {
                let __this = #wm::__private::Arc::clone(&__this);
                #wm::__private::Box::pin(async move {
                    let _ = &__this;
                    #(#lets)*
                    #conv
                })
            }),
        }
    }})
}

fn gen_exception_handler(
    f: &mut ImplItemFn,
    types: Vec<Type>,
    status: Option<TokenStream2>,
    type_name: &str,
    wm: &TokenStream2,
) -> syn::Result<TokenStream2> {
    let mname = &f.sig.ident;
    let display = format!("{type_name}::{mname}");
    if f.sig.asyncness.is_some() {
        return Err(syn::Error::new(
            f.sig.span(),
            "#[exception_handler] methods must not be async",
        ));
    }
    let mut args = Vec::new();
    let mut checks = Vec::new();
    let mut declared_err: Option<Type> = None;
    for input in f.sig.inputs.iter() {
        let FnArg::Typed(pt) = input else { continue };
        let Type::Reference(r) = &*pt.ty else {
            return Err(syn::Error::new(
                pt.ty.span(),
                "exception handler parameters are references: `e: &MyError`, `err: &HandlerError` or `req: &Request`",
            ));
        };
        match last_ident(&r.elem).as_deref() {
            Some("Request") => args.push(quote!(__req)),
            Some("HandlerError") => args.push(quote!(__err)),
            _ => {
                let et = &*r.elem;
                declared_err = Some(et.clone());
                args.push(quote!(__cause));
                checks.push(quote!(let __cause: &#et = #wm::error::find_cause::<#et>(__err)?;));
            }
        }
    }
    let types: Vec<Type> = if types.is_empty() {
        match &declared_err {
            Some(t) => vec![t.clone()],
            None => {
                return Err(syn::Error::new(
                    f.sig.span(),
                    "#[exception_handler] needs the error type: #[exception_handler(MyError)] or a parameter `e: &MyError`",
                ));
            }
        }
    } else {
        types
    };
    let any_match = quote!(#( #wm::error::find_cause::<#types>(__err).is_some() )||*);
    let call = if has_receiver(f) {
        quote!(__this.#mname(#(#args),*))
    } else {
        quote!(Self::#mname(#(#args),*))
    };
    let conv = conversion(&f.sig.output, call, wm, false);
    let status = match status {
        Some(s) => quote!(::core::option::Option::Some(#s)),
        None => quote!(::core::option::Option::None),
    };
    Ok(quote! {{
        let __this = #wm::__private::Arc::clone(&self);
        #wm::ExceptionHandlerMethod {
            name: ::std::string::String::from(#display),
            response_status: #status,
            handle: #wm::__private::Arc::new(move |__err: &#wm::HandlerError, __req: &#wm::Request| {
                let _ = (&__this, __req);
                if !(#any_match) {
                    return ::core::option::Option::None;
                }
                #(#checks)*
                ::core::option::Option::Some(#conv)
            }),
        }
    }})
}

fn process_impl(
    imp: &mut ItemImpl,
    view_strings: bool,
    wm: &TokenStream2,
) -> syn::Result<Generated> {
    let type_name = match &*imp.self_ty {
        Type::Path(p) => p
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default(),
        _ => "Controller".to_string(),
    };
    let mut gen_ = Generated {
        handlers: Vec::new(),
        exception_handlers: Vec::new(),
        needs_component: false,
    };
    for item in imp.items.iter_mut() {
        let ImplItem::Fn(f) = item else { continue };
        let mut mapping: Option<MappingArgs> = None;
        let mut status: Option<TokenStream2> = None;
        let mut exception: Option<Vec<Type>> = None;
        let mut response_body = false;
        let mut err: Option<syn::Error> = None;
        f.attrs.retain(|a| {
            let n = attr_name(a).unwrap_or_default();
            if let Some((_, dm)) = MAPPINGS.iter().find(|(m, _)| *m == n) {
                let tokens = match &a.meta {
                    syn::Meta::List(l) => l.tokens.clone(),
                    _ => TokenStream2::new(),
                };
                match parse_mapping_args(tokens, *dm, wm) {
                    Ok(m) => mapping = Some(m),
                    Err(e) => err = Some(e),
                }
                return false;
            }
            match n.as_str() {
                "response_status" => {
                    match status_expr(a, wm) {
                        Ok(s) => status = Some(s),
                        Err(e) => err = Some(e),
                    }
                    false
                }
                "response_body" => {
                    response_body = true;
                    false
                }
                "exception_handler" => {
                    let types = match &a.meta {
                        syn::Meta::List(l) => syn::parse::Parser::parse2(
                            Punctuated::<Type, Token![,]>::parse_terminated,
                            l.tokens.clone(),
                        )
                        .map(|p| p.into_iter().collect()),
                        _ => Ok(Vec::new()),
                    };
                    match types {
                        Ok(t) => exception = Some(t),
                        Err(e) => err = Some(e),
                    }
                    false
                }
                "post_construct" | "pre_destroy" | "event_listener" | "bean" => {
                    gen_.needs_component = true;
                    true
                }
                _ => true,
            }
        });
        if let Some(e) = err {
            return Err(e);
        }
        if let Some(types) = exception {
            gen_.exception_handlers.push(gen_exception_handler(
                f,
                types,
                status.clone(),
                &type_name,
                wm,
            )?);
        } else if let Some(m) = mapping {
            gen_.handlers.push(handler_method(
                f,
                m,
                status,
                view_strings && !response_body,
                &type_name,
                wm,
            )?);
        }
    }
    Ok(gen_)
}

fn controller_impl(mut imp: ItemImpl, view_strings: bool) -> syn::Result<TokenStream2> {
    let wm = webmvc_path();
    let g = process_impl(&mut imp, view_strings, &wm)?;
    let self_ty = &imp.self_ty;
    let (handlers, ex) = (&g.handlers, &g.exception_handlers);
    let component = g
        .needs_component
        .then(|| quote!(#[#wm::__private::component]));
    Ok(quote! {
        #component
        #imp
        impl #wm::Controller for #self_ty {
            fn type_mapping(&self) -> #wm::RequestMappingInfo {
                Self::__ultrafast_type_mapping()
            }
            fn handler_methods(self: #wm::__private::Arc<Self>) -> ::std::vec::Vec<#wm::HandlerMethod> {
                ::std::vec![#(#handlers),*]
            }
        }
        impl #wm::ExceptionHandlers for #self_ty {
            fn exception_handlers(self: #wm::__private::Arc<Self>) -> ::std::vec::Vec<#wm::ExceptionHandlerMethod> {
                ::std::vec![#(#ex),*]
            }
        }
    })
}

fn advice_impl(mut imp: ItemImpl) -> syn::Result<TokenStream2> {
    let wm = webmvc_path();
    let g = process_impl(&mut imp, false, &wm)?;
    if let Some(h) = g.handlers.first() {
        return Err(syn::Error::new(
            h.span(),
            "request mappings belong in a #[rest_controller], not in an advice",
        ));
    }
    let self_ty = &imp.self_ty;
    let ex = &g.exception_handlers;
    let component = g
        .needs_component
        .then(|| quote!(#[#wm::__private::component]));
    Ok(quote! {
        #component
        #imp
        impl #wm::ExceptionHandlers for #self_ty {
            fn exception_handlers(self: #wm::__private::Arc<Self>) -> ::std::vec::Vec<#wm::ExceptionHandlerMethod> {
                ::std::vec![#(#ex),*]
            }
        }
    })
}

fn stereotype_entry(
    stereotype: &str,
    args: TokenStream,
    item: TokenStream,
    view_strings: bool,
) -> TokenStream {
    let wm = webmvc_path();
    let item: Item = match syn::parse(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error().into(),
    };
    let advice = stereotype.ends_with("advice");
    let r = match item {
        Item::Struct(s) => {
            let provides = if advice {
                quote!(dyn #wm::ExceptionHandlers)
            } else {
                quote!(dyn #wm::Controller, dyn #wm::ExceptionHandlers)
            };
            let stereo = if advice {
                "controller_advice"
            } else {
                stereotype
            };
            controller_struct(stereo, provides, args.into(), s)
        }
        Item::Impl(i) if advice => advice_impl(i),
        Item::Impl(i) => controller_impl(i, view_strings),
        other => Err(syn::Error::new(
            other.span(),
            format!("#[{stereotype}] applies to a struct and to its impl block"),
        )),
    };
    r.unwrap_or_else(|e| e.to_compile_error()).into()
}

/// Spring: `@RestController`. On the struct: registers the bean (arguments go to
/// `#[component]`, e.g. `name = ".."`) and reads a type-level `#[request_mapping]` placed
/// below it. On the impl block: generates the handler methods. Return values are written as
/// response bodies.
#[proc_macro_attribute]
pub fn rest_controller(args: TokenStream, item: TokenStream) -> TokenStream {
    stereotype_entry("rest_controller", args, item, false)
}

/// Spring: `@Controller`. Like [`macro@rest_controller`], but a handler returning `String`
/// renders the view of that name (a `ViewResolver` bean) unless it has `#[response_body]`.
#[proc_macro_attribute]
pub fn controller(args: TokenStream, item: TokenStream) -> TokenStream {
    stereotype_entry("controller", args, item, true)
}

/// Spring: `@ControllerAdvice` (global `#[exception_handler]` methods).
#[proc_macro_attribute]
pub fn controller_advice(args: TokenStream, item: TokenStream) -> TokenStream {
    stereotype_entry("controller_advice", args, item, false)
}

/// Spring: `@RestControllerAdvice` (same as [`macro@controller_advice`]: bodies are always
/// written as response bodies).
#[proc_macro_attribute]
pub fn rest_controller_advice(args: TokenStream, item: TokenStream) -> TokenStream {
    stereotype_entry("rest_controller_advice", args, item, false)
}

fn misplaced(name: &str, item: TokenStream) -> TokenStream {
    let item = TokenStream2::from(item);
    let msg = format!(
        "#[{name}] is only valid on a method of a #[rest_controller] / #[controller] impl block \
         (or below #[rest_controller] on the struct for #[request_mapping]); place the \
         controller attribute first"
    );
    let e = syn::Error::new(Span::call_site(), msg).to_compile_error();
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
    request_mapping: "Spring: `@RequestMapping` (paths, `method`, `params`, `headers`, `consumes`, `produces`). Read by the controller macros.",
    get_mapping: "Spring: `@GetMapping`. Read by the controller macros.",
    post_mapping: "Spring: `@PostMapping`. Read by the controller macros.",
    put_mapping: "Spring: `@PutMapping`. Read by the controller macros.",
    delete_mapping: "Spring: `@DeleteMapping`. Read by the controller macros.",
    patch_mapping: "Spring: `@PatchMapping`. Read by the controller macros.",
    exception_handler: "Spring: `@ExceptionHandler`. Read by the controller and advice macros.",
    response_status: "Spring: `@ResponseStatus` on a handler method. Read by the controller macros.",
}
