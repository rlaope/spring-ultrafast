//! Attribute macros for `ultrafast-context-support`.
//!
//! * `#[cacheable]`, `#[cache_put]`, `#[cache_evict]` (Spring: `@Cacheable`, `@CachePut`,
//!   `@CacheEvict`) rewrite the method body in place, like `#[transactional]` does, so they
//!   compose with it on the same method and self-invocation is cached too.
//! * `#[scheduling]` on an `impl` block plus `#[scheduled(..)]` on its methods (Spring:
//!   `@EnableScheduling` + `@Scheduled`).
//! * `#[async_method]` (Spring: `@Async`).

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Expr, ExprLit, FnArg, ImplItem, ItemFn, ItemImpl, Lit, LitStr, Meta, Pat,
    ReturnType, Token, Type,
};

/// Path to `ultrafast-context-support` from the calling crate.
fn cs_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-context-support") {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            return quote!(::#id);
        }
        Ok(FoundCrate::Itself) => return quote!(::ultrafast_context_support),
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
            quote!(::#id::context_support)
        }
        _ => quote!(::ultrafast_context_support),
    }
}

fn str_lit(e: &Expr) -> syn::Result<String> {
    match e {
        Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) => Ok(s.value()),
        _ => Err(syn::Error::new_spanned(e, "expected a string literal")),
    }
}

/// A string or integer literal, as text.
fn text_lit(e: &Expr) -> syn::Result<String> {
    match e {
        Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) => Ok(s.value()),
        Expr::Lit(ExprLit {
            lit: Lit::Int(i), ..
        }) => Ok(i.base10_digits().to_string()),
        _ => Err(syn::Error::new_spanned(
            e,
            "expected an integer or a string literal (a `${..}` placeholder)",
        )),
    }
}

fn bool_arg(m: &Meta) -> syn::Result<bool> {
    match m {
        Meta::Path(_) => Ok(true),
        Meta::NameValue(nv) => match &nv.value {
            Expr::Lit(ExprLit {
                lit: Lit::Bool(b), ..
            }) => Ok(b.value),
            other => Err(syn::Error::new_spanned(other, "expected true or false")),
        },
        Meta::List(l) => Err(syn::Error::new_spanned(l, "expected a flag")),
    }
}

// ------------------------------------------------------------------------ caching

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Cacheable,
    Put,
    Evict,
}

#[derive(Default, Clone)]
struct CacheArgs {
    names: Vec<String>,
    key: Option<String>,
    condition: Option<String>,
    unless: Option<String>,
    manager: Option<String>,
    all_entries: bool,
    before_invocation: bool,
}

impl Parse for CacheArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut a = CacheArgs::default();
        while input.peek(LitStr) {
            let s: LitStr = input.parse()?;
            a.names.push(s.value());
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            } else {
                break;
            }
        }
        let metas = Punctuated::<Meta, Token![,]>::parse_terminated(input)?;
        for m in metas {
            let name = m
                .path()
                .get_ident()
                .map(|i| i.to_string())
                .unwrap_or_default();
            match (&m, name.as_str()) {
                (Meta::NameValue(nv), "value" | "cache_name") => a.names.push(str_lit(&nv.value)?),
                (Meta::NameValue(nv), "key") => a.key = Some(str_lit(&nv.value)?),
                (Meta::NameValue(nv), "condition") => a.condition = Some(str_lit(&nv.value)?),
                (Meta::NameValue(nv), "unless") => a.unless = Some(str_lit(&nv.value)?),
                (Meta::NameValue(nv), "cache_manager") => a.manager = Some(str_lit(&nv.value)?),
                (_, "all_entries") => a.all_entries = bool_arg(&m)?,
                (_, "before_invocation") => a.before_invocation = bool_arg(&m)?,
                _ => {
                    return Err(syn::Error::new_spanned(
                        &m,
                        "unknown argument; expected cache names (string literals), key, condition, \
                         unless, cache_manager, all_entries, before_invocation",
                    ));
                }
            }
        }
        Ok(a)
    }
}

/// `Ok` type of a `Result<T, E>` return type.
fn result_ok_type(ret: &ReturnType) -> Option<Type> {
    let ReturnType::Type(_, t) = ret else {
        return None;
    };
    let Type::Path(p) = &**t else { return None };
    let last = p.path.segments.last()?;
    if !last.ident.to_string().ends_with("Result") {
        return None;
    }
    let syn::PathArguments::AngleBracketed(ab) = &last.arguments else {
        return None;
    };
    match ab.args.first()? {
        syn::GenericArgument::Type(t) => Some(t.clone()),
        _ => None,
    }
}

fn param_idents(sig: &syn::Signature) -> syn::Result<Vec<syn::Ident>> {
    let mut out = Vec::new();
    for a in &sig.inputs {
        if let FnArg::Typed(t) = a {
            match &*t.pat {
                Pat::Ident(i) => out.push(i.ident.clone()),
                other => {
                    return Err(syn::Error::new_spanned(
                        other,
                        "cache attributes need plain identifier parameters (they become the \
                         `#name` variables of key expressions)",
                    ));
                }
            }
        }
    }
    Ok(out)
}

fn opt_str(s: &Option<String>) -> TokenStream2 {
    match s {
        Some(s) => quote!(::core::option::Option::Some(#s)),
        None => quote!(::core::option::Option::None),
    }
}

fn cache_rewrite(kind: Kind, f: &mut ItemFn, args: &CacheArgs) -> syn::Result<()> {
    let attr_name = match kind {
        Kind::Cacheable => "cacheable",
        Kind::Put => "cache_put",
        Kind::Evict => "cache_evict",
    };
    if args.names.is_empty() {
        return Err(syn::Error::new(
            Span::call_site(),
            format!("#[{attr_name}] needs at least one cache name: #[{attr_name}(\"name\")]"),
        ));
    }
    let cs = cs_path();
    let ps = param_idents(&f.sig)?;
    let names = &args.names;
    let manager = opt_str(&args.manager);
    let ret_ty = match &f.sig.output {
        ReturnType::Type(_, t) => quote!(#t),
        ReturnType::Default => quote!(()),
    };
    let ok_ty = result_ok_type(&f.sig.output);
    let is_result = ok_ty.is_some();
    let val_ty = match &ok_ty {
        Some(t) => quote!(#t),
        None => ret_ty.clone(),
    };
    // Only the variables an expression mentions are converted to SpEL values.
    let exprs: String = [&args.key, &args.condition, &args.unless]
        .iter()
        .filter_map(|o| o.as_deref())
        .collect::<Vec<_>>()
        .join(" ");
    let mentions = |v: &str| exprs.contains(&format!("#{v}"));
    let pushes: Vec<TokenStream2> = ps
        .iter()
        .enumerate()
        .flat_map(|(i, id)| {
            [id.to_string(), format!("p{i}"), format!("a{i}")]
                .into_iter()
                .filter(|v| mentions(v))
                .map(|v| quote! { __uf_vars.push((#v, #cs::__to_spel!(&#id))); })
                .collect::<Vec<_>>()
        })
        .collect();
    let bind_result = mentions("result");
    let key_parts = ps.iter().map(|id| quote!(#cs::__key_text!(&#id)));
    let key_expr = match &args.key {
        Some(k) => quote!(#cs::__private::KeyContext::new(&__uf_vars).eval_key(#k)),
        None => quote!(#cs::__private::default_key(&[#(#key_parts),*])),
    };
    let condition = opt_str(&args.condition);
    let unless = opt_str(&args.unless);
    let all_entries = args.all_entries;
    let before_invocation = args.before_invocation;

    let body = f.block.clone();
    let run = if f.sig.asyncness.is_some() {
        quote!((async { let __uf_inner: #ret_ty = #body; __uf_inner }).await)
    } else {
        quote!((|| -> #ret_ty { let __uf_inner: #ret_ty = #body; __uf_inner })())
    };
    let hit = if is_result {
        quote!(return ::core::result::Result::Ok(__uf_hit))
    } else {
        quote!(return __uf_hit)
    };
    let (store_pat, store_val) = if is_result {
        (
            quote!(if let ::core::result::Result::Ok(__uf_ok) = &__uf_ret),
            quote!(__uf_ok),
        )
    } else {
        (quote!(if true), quote!(&__uf_ret))
    };
    let lookup = if kind == Kind::Cacheable {
        quote! {
            if let ::core::option::Option::Some(__uf_k) = &__uf_key {
                if let ::core::option::Option::Some(__uf_hit) =
                    #cs::__private::lookup::<#val_ty>(&__uf_caches, __uf_k)
                {
                    #hit;
                }
            }
        }
    } else {
        quote!()
    };
    let result_val = if bind_result {
        quote!(::core::option::Option::Some(#cs::__to_spel!(#store_val)))
    } else {
        quote!(::core::option::Option::None)
    };
    let succeeded = if is_result {
        quote!(__uf_ret.is_ok())
    } else {
        quote!(true)
    };
    let tail = match kind {
        Kind::Cacheable | Kind::Put => quote! {
            #store_pat {
                if let ::core::option::Option::Some(__uf_k) = &__uf_key {
                    if !#cs::__private::KeyContext::new(&__uf_vars)
                        .with_result(#result_val)
                        .unless(#unless)
                    {
                        #cs::__private::store::<#val_ty>(&__uf_caches, __uf_k, #store_val);
                    }
                }
            }
            __uf_ret
        },
        Kind::Evict => quote! {
            if !#before_invocation && __uf_active && #succeeded {
                #cs::__private::evict(&__uf_caches, __uf_key.as_ref(), #all_entries);
            }
            __uf_ret
        },
    };
    let before_evict = if kind == Kind::Evict {
        quote! {
            if #before_invocation && __uf_active {
                #cs::__private::evict(&__uf_caches, __uf_key.as_ref(), #all_entries);
            }
        }
    } else {
        quote!()
    };
    let key_decl = if kind == Kind::Evict && all_entries {
        quote!(let __uf_key: ::core::option::Option<#cs::CacheKey> = ::core::option::Option::None;)
    } else {
        quote!(let __uf_key: ::core::option::Option<#cs::CacheKey> =
            if __uf_active { ::core::option::Option::Some(#key_expr) } else { ::core::option::Option::None };)
    };

    let new_block: syn::Block = syn::parse2(quote! {{
        let __uf_caches = #cs::__private::resolve_caches(&[#(#names),*], #manager);
        #[allow(unused_mut)]
        let __uf_vars: #cs::__private::Vars = {
            let mut __uf_vars: #cs::__private::Vars = ::std::vec::Vec::new();
            #(#pushes)*
            __uf_vars
        };
        let __uf_active = #cs::__private::KeyContext::new(&__uf_vars).condition(#condition);
        #key_decl
        #lookup
        #before_evict
        let __uf_ret: #ret_ty = #run;
        #tail
    }})?;
    *f.block = new_block;
    f.attrs
        .push(syn::parse_quote!(#[allow(clippy::needless_return, unreachable_code)]));
    Ok(())
}

fn cache_attr(kind: Kind, attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = match syn::parse::<CacheArgs>(attr) {
        Ok(a) => a,
        Err(e) => return e.to_compile_error().into(),
    };
    match syn::parse::<ItemFn>(item) {
        Ok(mut f) => {
            if let Err(e) = cache_rewrite(kind, &mut f, &args) {
                return e.to_compile_error().into();
            }
            quote!(#f).into()
        }
        Err(e) => e.to_compile_error().into(),
    }
}

/// Spring: `@Cacheable`. `#[cacheable("books", key = "#isbn", condition = "..", unless = "#result == null")]`.
/// The cached value is the returned value (the `Ok` value of a `Result`); it must be `Clone`.
/// Without `key` the key is the `Debug` text of the parameters. Works on `fn` and `async fn`
/// and composes with `#[transactional]`.
#[proc_macro_attribute]
pub fn cacheable(attr: TokenStream, item: TokenStream) -> TokenStream {
    cache_attr(Kind::Cacheable, attr, item)
}

/// Spring: `@CachePut` (always runs the method, then stores the result).
#[proc_macro_attribute]
pub fn cache_put(attr: TokenStream, item: TokenStream) -> TokenStream {
    cache_attr(Kind::Put, attr, item)
}

/// Spring: `@CacheEvict` (`all_entries`, `before_invocation`).
#[proc_macro_attribute]
pub fn cache_evict(attr: TokenStream, item: TokenStream) -> TokenStream {
    cache_attr(Kind::Evict, attr, item)
}

// ------------------------------------------------------------------------ scheduling

#[derive(Default)]
struct SchedArgs {
    cron: Option<String>,
    fixed_rate: Option<String>,
    fixed_delay: Option<String>,
    initial_delay: Option<String>,
}

impl Parse for SchedArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut a = SchedArgs::default();
        let metas = Punctuated::<Meta, Token![,]>::parse_terminated(input)?;
        for m in metas {
            let name = m
                .path()
                .get_ident()
                .map(|i| i.to_string())
                .unwrap_or_default();
            let Meta::NameValue(nv) = &m else {
                return Err(syn::Error::new_spanned(&m, "expected `name = value`"));
            };
            match name.as_str() {
                "cron" => a.cron = Some(str_lit(&nv.value)?),
                "fixed_rate_ms" => a.fixed_rate = Some(text_lit(&nv.value)?),
                "fixed_delay_ms" => a.fixed_delay = Some(text_lit(&nv.value)?),
                "initial_delay_ms" => a.initial_delay = Some(text_lit(&nv.value)?),
                _ => {
                    return Err(syn::Error::new_spanned(
                        &m,
                        "unknown #[scheduled] argument; expected cron, fixed_rate_ms, \
                         fixed_delay_ms, initial_delay_ms",
                    ));
                }
            }
        }
        let n = [&a.cron, &a.fixed_rate, &a.fixed_delay]
            .iter()
            .filter(|x| x.is_some())
            .count();
        if n != 1 {
            return Err(syn::Error::new(
                Span::call_site(),
                "Exactly one of the 'cron', 'fixed_delay_ms' or 'fixed_rate_ms' attributes is required",
            ));
        }
        if a.initial_delay.is_some() && a.cron.is_some() {
            return Err(syn::Error::new(
                Span::call_site(),
                "'initial_delay_ms' is not supported for cron triggers",
            ));
        }
        Ok(a)
    }
}

/// Marker read by [`macro@scheduling`]; alone it is an error.
///
/// Spring: `@Scheduled`. Exactly one of `cron = "0 */5 * * * *"` (six fields, Spring syntax),
/// `fixed_rate_ms = 1000`, `fixed_delay_ms = 1000`; optional `initial_delay_ms` (not with
/// `cron`). A string value may be a `${property}` placeholder. The method takes `&self`, may be
/// `async`, and may return `()` or `Result<(), E: Display>`.
#[proc_macro_attribute]
pub fn scheduled(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let item = TokenStream2::from(item);
    let e = syn::Error::new(
        Span::call_site(),
        "#[scheduled] is only valid on a method of an impl block annotated with #[scheduling]",
    )
    .to_compile_error();
    quote!(#e #item).into()
}

/// Spring: `@EnableScheduling` + the `@Scheduled` scan, for one bean type. Put it on the
/// bean's `impl` block; every `#[scheduled(..)]` method is run by the scheduler bean the
/// context registers (inert when no bean has such methods).
#[proc_macro_attribute]
pub fn scheduling(attr: TokenStream, item: TokenStream) -> TokenStream {
    if !attr.is_empty() {
        return syn::Error::new(Span::call_site(), "#[scheduling] takes no arguments")
            .to_compile_error()
            .into();
    }
    let mut imp = match syn::parse::<ItemImpl>(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error().into(),
    };
    let cs = cs_path();
    let self_ty = imp.self_ty.clone();
    let mut specs = Vec::new();
    for it in &mut imp.items {
        let ImplItem::Fn(m) = it else { continue };
        let mut found: Vec<Attribute> = Vec::new();
        m.attrs.retain(|a| {
            let is = a
                .path()
                .segments
                .last()
                .is_some_and(|s| s.ident == "scheduled");
            if is {
                found.push(a.clone());
            }
            !is
        });
        for a in found {
            let args = match &a.meta {
                Meta::List(l) => match l.parse_args::<SchedArgs>() {
                    Ok(a) => a,
                    Err(e) => return e.to_compile_error().into(),
                },
                _ => {
                    return syn::Error::new_spanned(
                        &a,
                        "use #[scheduled(cron = \"..\")] / fixed_rate_ms / fixed_delay_ms",
                    )
                    .to_compile_error()
                    .into();
                }
            };
            let has_self = m.sig.inputs.first().is_some_and(
                |i| matches!(i, FnArg::Receiver(r) if r.reference.is_some() && r.mutability.is_none()),
            );
            if m.sig.inputs.len() != 1 || !has_self {
                return syn::Error::new_spanned(
                    &m.sig,
                    "#[scheduled] methods take only `&self` (Spring: no-argument methods)",
                )
                .to_compile_error()
                .into();
            }
            let id = &m.sig.ident;
            let name = id.to_string();
            let call = if m.sig.asyncness.is_some() {
                quote!(__uf_bean.#id().await)
            } else {
                quote!(__uf_bean.#id())
            };
            let (cron, fr, fd, init) = (
                opt_str(&args.cron),
                opt_str(&args.fixed_rate),
                opt_str(&args.fixed_delay),
                opt_str(&args.initial_delay),
            );
            specs.push(quote! {
                #cs::__private::ScheduledSpec {
                    method: #name,
                    cron: #cron,
                    fixed_rate: #fr,
                    fixed_delay: #fd,
                    initial_delay: #init,
                    run: |__uf_inst: &#cs::__private::Instance| {
                        let __uf_bean = #cs::__private::downcast::<#self_ty>(__uf_inst)?;
                        ::core::option::Option::Some(::std::boxed::Box::pin(async move {
                            #cs::__private::TaskOutcome::report(#call, #name);
                        }) as #cs::__private::BoxFuture)
                    },
                }
            });
        }
    }
    if specs.is_empty() {
        return syn::Error::new(
            Span::call_site(),
            "#[scheduling] found no #[scheduled] method in this impl block",
        )
        .to_compile_error()
        .into();
    }
    let ty_name = quote!(#self_ty).to_string();
    quote! {
        #imp
        #cs::__private::inventory::submit! {
            #cs::__private::ScheduledRegistration {
                name: #ty_name,
                type_key: || #cs::__private::TypeKey::of::<#self_ty>(),
                tasks: &[#(#specs),*],
            }
        }
    }
    .into()
}

// ------------------------------------------------------------------------ async

/// Spring: `@Async`. The body runs on an executor (`#[async_method]` = the default executor,
/// `#[async_method("name")]` = the executor bean of that name) and the call returns an
/// `AsyncHandle<T>` immediately. No `&self` receiver (the work moves to another task): use
/// `self: Arc<Self>` or a free function; every argument must be `'static`.
#[proc_macro_attribute]
pub fn async_method(attr: TokenStream, item: TokenStream) -> TokenStream {
    let qualifier = if attr.is_empty() {
        None
    } else {
        match syn::parse::<LitStr>(attr) {
            Ok(s) => Some(s.value()),
            Err(e) => return e.to_compile_error().into(),
        }
    };
    let mut f = match syn::parse::<ItemFn>(item) {
        Ok(f) => f,
        Err(e) => return e.to_compile_error().into(),
    };
    for a in &f.sig.inputs {
        if let FnArg::Receiver(r) = a
            && r.reference.is_some()
        {
            return syn::Error::new_spanned(
                r,
                "#[async_method] needs an owned receiver (`self: Arc<Self>`) because the \
                     body runs on another task",
            )
            .to_compile_error()
            .into();
        }
    }
    let cs = cs_path();
    let ret = match &f.sig.output {
        ReturnType::Type(_, t) => quote!(#t),
        ReturnType::Default => quote!(()),
    };
    let q = opt_str(&qualifier);
    let body = f.block.clone();
    let new_block: syn::Block = match syn::parse2(quote! {{
        #cs::__private::submit::<#ret, _>(#q, async move {
            let __uf_ret: #ret = #body;
            __uf_ret
        })
    }}) {
        Ok(b) => b,
        Err(e) => return e.to_compile_error().into(),
    };
    *f.block = new_block;
    f.sig.asyncness = None;
    f.sig.output = syn::parse_quote!(-> #cs::AsyncHandle<#ret>);
    f.attrs
        .push(syn::parse_quote!(#[allow(clippy::needless_return, unreachable_code)]));
    quote!(#f).into()
}
