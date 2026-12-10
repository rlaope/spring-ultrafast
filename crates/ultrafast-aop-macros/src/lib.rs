//! Compile-time aspect weaving for `ultrafast-aop`.
//!
//! `#[aspect]` declares aspects (struct: singleton; impl: advice). `#[advised]` marks join
//! points: it reads the crate's module tree from disk, collects every `#[aspect]` impl,
//! evaluates their pointcuts against each method of the advised item, and rewrites the
//! matching method bodies with the advice inlined.

use std::path::{Path, PathBuf};

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{ToTokens, format_ident, quote};
use syn::{
    Attribute, Expr, ExprLit, FnArg, ImplItem, ImplItemFn, Item, ItemFn, ItemImpl, ItemStruct, Lit,
    LitStr, Meta, ReturnType, Signature, Type, Visibility,
};

use ultrafast_pointcut::{MethodSignature, Pointcut, normalize_type};

const ADVICE: &[&str] = &[
    "around",
    "before",
    "after",
    "after_returning",
    "after_throwing",
];

/// Spring's per-aspect precedence of advice kinds (5.2.7+): Around, Before, After,
/// AfterReturning, AfterThrowing (highest first; the highest is outermost).
fn kind_rank(k: &str) -> usize {
    ADVICE.iter().position(|x| *x == k).unwrap_or(99)
}

fn aop_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-aop") {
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
            quote!(::#id::aop)
        }
        _ => quote!(::ultrafast_aop),
    }
}

fn attr_name(a: &Attribute) -> String {
    a.path()
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}

fn attr_full_path(a: &Attribute) -> String {
    let p = a
        .path()
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::");
    // `#[tag(audited)]` declares the custom annotation `audited`.
    if p.rsplit("::").next() == Some("tag")
        && let Ok(inner) = a.parse_args::<syn::Path>()
    {
        return inner
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            .join("::");
    }
    p
}

fn ty_string(t: &Type) -> String {
    normalize_type(&t.to_token_stream().to_string())
}

// ------------------------------------------------------------------------------ #[aspect]

/// Spring: `@Aspect`.
///
/// - On a struct (which must implement `Default`): implements `Aspect` with a lazily created
///   singleton. `#[aspect(order = n)]` sets precedence (Spring `@Order`: lower = outermost).
/// - On the struct's `impl` block: declares advice with `#[before("pointcut")]`,
///   `#[after_returning("..")]`, `#[after_throwing("..")]`, `#[after("..")]`,
///   `#[around("..")]`, and named pointcuts `#[pointcut("..")] fn name() {}`. Pointcut
///   expressions are checked here at compile time.
#[proc_macro_attribute]
pub fn aspect(args: TokenStream, item: TokenStream) -> TokenStream {
    if let Ok(s) = syn::parse::<ItemStruct>(item.clone()) {
        if let Err(e) = parse_order(args.into()) {
            return e.to_compile_error().into();
        }
        let aop = aop_path();
        let ident = &s.ident;
        let (ig, tg, wc) = s.generics.split_for_impl();
        return quote! {
            #s
            impl #ig #aop::Aspect for #ident #tg #wc {
                fn aspect_of() -> &'static Self {
                    static __UF_ASPECT: #aop::__private::OnceLock<#ident> =
                        #aop::__private::OnceLock::new();
                    __UF_ASPECT.get_or_init(::core::default::Default::default)
                }
            }
        }
        .into();
    }
    match syn::parse::<ItemImpl>(item) {
        Ok(mut imp) => match expand_aspect_impl(&mut imp) {
            Ok(()) => quote!(#imp).into(),
            Err(e) => e.to_compile_error().into(),
        },
        Err(_) => syn::Error::new(
            Span::call_site(),
            "#[aspect] applies to a struct (the aspect singleton) or its impl block (the advice)",
        )
        .to_compile_error()
        .into(),
    }
}

fn parse_order(args: TokenStream2) -> syn::Result<Option<i32>> {
    if args.is_empty() {
        return Ok(None);
    }
    let mut order = None;
    let parser = syn::meta::parser(|meta| {
        if meta.path.is_ident("order") {
            let v: Expr = meta.value()?.parse()?;
            order = Some(int_expr(&v)?);
            Ok(())
        } else {
            Err(meta.error("expected `order = <int>`"))
        }
    });
    syn::parse::Parser::parse2(parser, args)?;
    Ok(order)
}

fn int_expr(v: &Expr) -> syn::Result<i32> {
    match v {
        Expr::Lit(ExprLit {
            lit: Lit::Int(i), ..
        }) => i.base10_parse(),
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => Ok(-int_expr(&u.expr)?),
        _ => Err(syn::Error::new_spanned(v, "expected an integer")),
    }
}

fn advice_attr(a: &Attribute) -> Option<(String, syn::Result<LitStr>)> {
    let n = attr_name(a);
    if !(ADVICE.contains(&n.as_str()) || n == "pointcut") || a.path().segments.len() > 1 {
        return None;
    }
    Some((n, a.parse_args::<LitStr>()))
}

fn expand_aspect_impl(imp: &mut ItemImpl) -> syn::Result<()> {
    let mut named: Vec<(String, Pointcut)> = Vec::new();
    // First pass: named pointcuts (so advice can reference them in any order).
    for it in &imp.items {
        if let ImplItem::Fn(f) = it {
            for a in &f.attrs {
                if let Some((k, lit)) = advice_attr(a)
                    && k == "pointcut"
                {
                    let lit = lit?;
                    let pc = Pointcut::parse(&lit.value())
                        .map_err(|e| syn::Error::new(lit.span(), e.to_string()))?;
                    named.push((f.sig.ident.to_string(), pc));
                }
            }
        }
    }
    for it in &mut imp.items {
        let ImplItem::Fn(f) = it else { continue };
        let mut kinds = Vec::new();
        for a in &f.attrs {
            if let Some((k, lit)) = advice_attr(a) {
                let lit = lit?;
                let pc = Pointcut::parse(&lit.value())
                    .map_err(|e| syn::Error::new(lit.span(), e.to_string()))?;
                // References not defined in this aspect are resolved crate-wide by the weaver.
                for r in pc.references() {
                    let _ = named.iter().any(|(n, _)| *n == r);
                }
                kinds.push(k);
            }
        }
        if kinds.len() > 1 {
            return Err(syn::Error::new_spanned(
                &f.sig.ident,
                "a method can carry only one advice / pointcut attribute",
            ));
        }
        if let Some(k) = kinds.first() {
            check_advice_signature(k, f)?;
            f.attrs.retain(|a| advice_attr(a).is_none());
            // Woven call sites live in other modules of the crate.
            if matches!(f.vis, Visibility::Inherited) {
                f.vis = syn::parse_quote!(pub(crate));
            }
            f.attrs.push(syn::parse_quote!(#[allow(dead_code)]));
        }
    }
    Ok(())
}

fn check_advice_signature(kind: &str, f: &ImplItemFn) -> syn::Result<()> {
    let n = f.sig.inputs.len();
    let has_self = matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_)));
    let ok = match kind {
        "pointcut" => n == 0,
        "before" | "after" | "after_returning" => has_self && n == 2,
        "after_throwing" => has_self && n == 3,
        "around" => has_self && n == 2,
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        let want = match kind {
            "pointcut" => "fn name() {}",
            "after_throwing" => "fn(&self, jp: &JoinPoint, err: &dyn std::fmt::Debug)",
            "around" => "fn<P: Proceed>(&self, pjp: P) -> P::Output (or async with AsyncProceed)",
            _ => "fn(&self, jp: &JoinPoint)",
        };
        Err(syn::Error::new_spanned(
            &f.sig,
            format!("#[{kind}] advice must have the signature `{want}`"),
        ))
    }
}

// ------------------------------------------------------------------------- crate scanning

#[derive(Clone)]
struct AdviceDecl {
    kind: String,
    method: String,
    pointcut: Pointcut,
    is_async: bool,
}

#[derive(Clone)]
struct AspectDecl {
    /// `crate::a::b::Type`.
    path: Vec<String>,
    order: i32,
    decl_index: usize,
    advice: Vec<AdviceDecl>,
    named: Vec<(String, Pointcut)>,
}

/// A struct seen during the scan: (module path, name, attribute paths, `order`).
type StructInfo = (Vec<String>, String, Vec<String>, Option<i32>);

#[derive(Default)]
struct Scan {
    aspects: Vec<AspectDecl>,
    /// (module path, struct name, attribute paths, order)
    structs: Vec<StructInfo>,
    /// (canonical file, module path, self type or fn name)
    advised: Vec<(PathBuf, Vec<String>, String)>,
    errors: Vec<String>,
}

fn has_attr(attrs: &[Attribute], name: &str) -> bool {
    attrs.iter().any(|a| attr_name(a) == name)
}

fn self_ty_name(t: &Type) -> String {
    match t {
        Type::Path(p) => p
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default(),
        other => ty_string(other),
    }
}

fn collect(items: &[Item], dir: &Path, file: &Path, modp: &[String], s: &mut Scan, depth: usize) {
    if depth > 64 {
        return;
    }
    for item in items {
        match item {
            Item::Struct(st) => {
                let order = st
                    .attrs
                    .iter()
                    .find(|a| attr_name(a) == "aspect")
                    .and_then(|a| match &a.meta {
                        Meta::List(l) => parse_order(l.tokens.clone()).ok().flatten(),
                        _ => None,
                    })
                    .or_else(|| {
                        st.attrs
                            .iter()
                            .find(|a| attr_name(a) == "order")
                            .and_then(|a| a.parse_args::<Expr>().ok())
                            .and_then(|e| int_expr(&e).ok())
                    });
                s.structs.push((
                    modp.to_vec(),
                    st.ident.to_string(),
                    st.attrs.iter().map(attr_full_path).collect(),
                    order,
                ));
            }
            Item::Impl(imp) if has_attr(&imp.attrs, "aspect") => {
                let ty = self_ty_name(&imp.self_ty);
                let mut path = vec!["crate".to_string()];
                path.extend(modp.iter().skip(1).cloned());
                path.push(ty.clone());
                let mut decl = AspectDecl {
                    path,
                    order: i32::MAX,
                    decl_index: s.aspects.len(),
                    advice: Vec::new(),
                    named: Vec::new(),
                };
                for it in &imp.items {
                    let ImplItem::Fn(f) = it else { continue };
                    for a in &f.attrs {
                        let Some((k, Ok(lit))) = advice_attr(a) else {
                            continue;
                        };
                        match Pointcut::parse(&lit.value()) {
                            Ok(pc) if k == "pointcut" => {
                                decl.named.push((f.sig.ident.to_string(), pc))
                            }
                            Ok(pc) => decl.advice.push(AdviceDecl {
                                kind: k,
                                method: f.sig.ident.to_string(),
                                pointcut: pc,
                                is_async: f.sig.asyncness.is_some(),
                            }),
                            Err(_) => {} // reported by #[aspect] itself
                        }
                    }
                }
                s.aspects.push(decl);
            }
            Item::Impl(imp) if has_attr(&imp.attrs, "advised") => {
                s.advised.push((
                    file.to_path_buf(),
                    modp.to_vec(),
                    self_ty_name(&imp.self_ty),
                ));
            }
            Item::Fn(f) if has_attr(&f.attrs, "advised") => {
                s.advised
                    .push((file.to_path_buf(), modp.to_vec(), f.sig.ident.to_string()));
            }
            Item::Mod(m) => {
                let name = m.ident.to_string();
                let mut child = modp.to_vec();
                child.push(name.clone());
                let path_attr = m.attrs.iter().find_map(|a| {
                    if attr_name(a) != "path" {
                        return None;
                    }
                    match &a.meta {
                        Meta::NameValue(nv) => match &nv.value {
                            Expr::Lit(ExprLit {
                                lit: Lit::Str(s), ..
                            }) => Some(s.value()),
                            _ => None,
                        },
                        _ => None,
                    }
                });
                if let Some((_, inline)) = &m.content {
                    collect(inline, &dir.join(&name), file, &child, s, depth + 1);
                    continue;
                }
                let candidates = match path_attr {
                    Some(p) => vec![dir.join(p)],
                    None => vec![
                        dir.join(format!("{name}.rs")),
                        dir.join(&name).join("mod.rs"),
                    ],
                };
                for c in candidates {
                    let Ok(src) = std::fs::read_to_string(&c) else {
                        continue;
                    };
                    match syn::parse_file(&src) {
                        Ok(f) => {
                            let is_mod_rs = c.file_name().is_some_and(|n| n == "mod.rs");
                            let child_dir = if is_mod_rs {
                                c.parent().map(Path::to_path_buf).unwrap_or_default()
                            } else {
                                dir.join(&name)
                            };
                            let canon = c.canonicalize().unwrap_or(c.clone());
                            collect(&f.items, &child_dir, &canon, &child, s, depth + 1);
                        }
                        Err(e) => s.errors.push(format!("{}: {e}", c.display())),
                    }
                    break;
                }
            }
            _ => {}
        }
    }
}

fn scan_root(root: &Path, crate_name: &str) -> Option<Scan> {
    let src = std::fs::read_to_string(root).ok()?;
    let file = syn::parse_file(&src).ok()?;
    let dir = root.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut s = Scan::default();
    let canon = root.canonicalize().unwrap_or(root.to_path_buf());
    collect(
        &file.items,
        &dir,
        &canon,
        &[crate_name.to_string()],
        &mut s,
        0,
    );
    // Struct-level orders.
    for a in &mut s.aspects {
        let ty = a.path.last().cloned().unwrap_or_default();
        let modp: Vec<String> = a.path[1..a.path.len() - 1].to_vec();
        if let Some(o) = s
            .structs
            .iter()
            .find(|(m, n, _, _)| *n == ty && m[1..] == modp[..])
            .and_then(|x| x.3)
        {
            a.order = o;
        }
    }
    Some(s)
}

fn root_candidates() -> Vec<PathBuf> {
    let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        return Vec::new();
    };
    let dir = PathBuf::from(dir);
    let krate = std::env::var("CARGO_CRATE_NAME").unwrap_or_default();
    let bin = std::env::var("CARGO_BIN_NAME").ok();
    let mut c = Vec::new();
    for name in [
        Some(krate.clone()),
        bin.clone(),
        Some(krate.replace('_', "-")),
    ]
    .into_iter()
    .flatten()
    {
        c.push(dir.join("tests").join(format!("{name}.rs")));
        c.push(dir.join("tests").join(&name).join("main.rs"));
        c.push(dir.join("examples").join(format!("{name}.rs")));
        c.push(dir.join("examples").join(&name).join("main.rs"));
        c.push(dir.join("benches").join(format!("{name}.rs")));
        c.push(dir.join("src").join("bin").join(format!("{name}.rs")));
    }
    if bin.is_some() {
        c.push(dir.join("src").join("main.rs"));
        c.push(dir.join("src").join("lib.rs"));
    } else {
        c.push(dir.join("src").join("lib.rs"));
        c.push(dir.join("src").join("main.rs"));
    }
    c.into_iter().filter(|p| p.is_file()).collect()
}

#[rustversion::since(1.88)]
fn source_file() -> Option<PathBuf> {
    proc_macro::Span::call_site()
        .local_file()
        .and_then(|p| p.canonicalize().ok())
}

#[rustversion::before(1.88)]
fn source_file() -> Option<PathBuf> {
    None
}

/// Finds the crate root whose module tree contains the invoking file and scans it.
fn scan_crate() -> Result<(Scan, Option<PathBuf>), String> {
    let krate = std::env::var("CARGO_CRATE_NAME").unwrap_or_else(|_| "crate".into());
    let here = source_file();
    let cands = root_candidates();
    let mut first = None;
    for root in &cands {
        let Some(scan) = scan_root(root, &krate) else {
            continue;
        };
        let contains = match &here {
            Some(h) => {
                root.canonicalize().ok().as_ref() == Some(h)
                    || scan.advised.iter().any(|(f, _, _)| f == h)
            }
            None => true,
        };
        if contains {
            return Ok((scan, here));
        }
        if first.is_none() {
            first = Some(scan);
        }
    }
    match first {
        Some(s) => Ok((s, here)),
        None => Err(format!(
            "#[advised]: could not read the crate source (looked for {} root files under \
             CARGO_MANIFEST_DIR)",
            cands.len()
        )),
    }
}

// --------------------------------------------------------------------------- #[advised]

struct Woven {
    aspect: AspectDecl,
    advice: AdviceDecl,
}

fn resolve(pc: &Pointcut, own: &AspectDecl, all: &[AspectDecl]) -> Result<Pointcut, String> {
    let lookup = |n: &str| -> Option<Pointcut> {
        own.named
            .iter()
            .chain(all.iter().flat_map(|a| a.named.iter()))
            .find(|(x, _)| x == n)
            .map(|(_, p)| p.clone())
    };
    pc.clone().resolve(&lookup, 0).map_err(|e| {
        format!(
            "in aspect {}: {}",
            own.path.last().cloned().unwrap_or_default(),
            e.0
        )
    })
}

fn signature_of(
    sig: &Signature,
    vis: &Visibility,
    attrs: &[Attribute],
    module_path: &[String],
    declaring: Option<String>,
    type_annotations: &[String],
) -> MethodSignature {
    MethodSignature {
        module_path: module_path.to_vec(),
        declaring_type: declaring,
        name: sig.ident.to_string(),
        param_types: sig
            .inputs
            .iter()
            .filter_map(|a| match a {
                FnArg::Typed(t) => Some(ty_string(&t.ty)),
                FnArg::Receiver(_) => None,
            })
            .collect(),
        return_type: match &sig.output {
            ReturnType::Default => "()".into(),
            ReturnType::Type(_, t) => ty_string(t),
        },
        is_pub: !matches!(vis, Visibility::Inherited),
        annotations: attrs.iter().map(attr_full_path).collect(),
        type_annotations: type_annotations.to_vec(),
    }
}

fn matching(m: &MethodSignature, is_async: bool, scan: &Scan) -> Result<Vec<Woven>, String> {
    let mut out = Vec::new();
    for a in &scan.aspects {
        for adv in &a.advice {
            let pc = resolve(&adv.pointcut, a, &scan.aspects)?;
            if !pc.matches(m) {
                continue;
            }
            if adv.kind == "around" && adv.is_async != is_async {
                continue;
            }
            out.push(Woven {
                aspect: a.clone(),
                advice: adv.clone(),
            });
        }
    }
    // Outermost first: aspect order, then declaration order, then advice kind.
    out.sort_by(|x, y| {
        (
            x.aspect.order,
            x.aspect.decl_index,
            kind_rank(&x.advice.kind),
        )
            .cmp(&(
                y.aspect.order,
                y.aspect.decl_index,
                kind_rank(&y.advice.kind),
            ))
    });
    Ok(out)
}

fn contains_impl_trait(t: &ReturnType) -> bool {
    match t {
        ReturnType::Default => false,
        ReturnType::Type(_, ty) => ty.to_token_stream().to_string().contains("impl"),
    }
}

/// Rewrites `block` with `woven` advice, innermost last.
fn weave(
    aop: &TokenStream2,
    sig: &Signature,
    block: &syn::Block,
    declaring: &str,
    woven: &[Woven],
) -> syn::Block {
    let is_async = sig.asyncness.is_some();
    let name = sig.ident.to_string();
    let sig_text = {
        let mut s = sig.clone();
        s.asyncness = None;
        normalize_type(&s.to_token_stream().to_string())
    };
    let ret_ann = match &sig.output {
        ReturnType::Type(_, t) if !contains_impl_trait(&sig.output) => quote!(: #t),
        ReturnType::Default => quote!(: ()),
        _ => quote!(),
    };
    let mut expr = if is_async {
        quote! {
            (async move {
                let __uf_r #ret_ann = #block;
                #[allow(unreachable_code)]
                __uf_r
            }).await
        }
    } else {
        quote! {
            (move || {
                let __uf_r #ret_ann = #block;
                #[allow(unreachable_code)]
                __uf_r
            })()
        }
    };
    for w in woven.iter().rev() {
        let path: syn::Path = syn::parse_str(&w.aspect.path.join("::")).expect("aspect path");
        let asp = quote!(<#path as #aop::Aspect>::aspect_of());
        let m = format_ident!("{}", w.advice.method);
        expr = match w.advice.kind.as_str() {
            "before" => quote! {{ #asp.#m(&__UF_JP); #expr }},
            "after_returning" => quote! {{
                let __uf_r = #expr;
                {
                    #[allow(unused_imports)]
                    use #aop::__private::{ProbePlain as _, ProbeResult as _};
                    if (&&#aop::__private::Probe(&__uf_r)).err().is_none() {
                        #asp.#m(&__UF_JP);
                    }
                }
                __uf_r
            }},
            "after_throwing" => quote! {{
                let __uf_g = #aop::__private::Finally(|| {
                    if ::std::thread::panicking() {
                        #asp.#m(&__UF_JP, &"panic");
                    }
                });
                let __uf_r = #expr;
                ::core::mem::drop(__uf_g);
                {
                    #[allow(unused_imports)]
                    use #aop::__private::{ProbePlain as _, ProbeResult as _};
                    if let ::core::option::Option::Some(__uf_e) =
                        (&&#aop::__private::Probe(&__uf_r)).err()
                    {
                        #asp.#m(&__UF_JP, __uf_e);
                    }
                }
                __uf_r
            }},
            "after" => quote! {{
                let __uf_g = #aop::__private::Finally(|| #asp.#m(&__UF_JP));
                let __uf_r = #expr;
                ::core::mem::drop(__uf_g);
                __uf_r
            }},
            "around" if is_async => quote! {
                #asp.#m(#aop::__private::AsyncProceedingJoinPoint::new(
                    &__UF_JP,
                    move || async move { #expr },
                )).await
            },
            "around" => quote! {
                #asp.#m(#aop::__private::ProceedingJoinPoint::new(&__UF_JP, move || #expr))
            },
            _ => expr,
        };
    }
    syn::parse_quote! {{
        static __UF_JP: #aop::__private::JoinPoint = #aop::__private::JoinPoint {
            kind: "method-execution",
            module_path: ::core::module_path!(),
            declaring_type: #declaring,
            method: #name,
            signature: #sig_text,
            is_async: #is_async,
        };
        #expr
    }}
}

/// A custom annotation for `@annotation(..)` / `@within(..)` pointcuts (Spring: a user-defined
/// `@interface`). `#[tag(audited)]` on a method is matched by `@annotation(audited)`; on a
/// struct or impl block by `@within(audited)`. The attribute itself expands to nothing.
#[proc_macro_attribute]
pub fn tag(args: TokenStream, item: TokenStream) -> TokenStream {
    if let Err(e) = syn::parse::<syn::Path>(args) {
        return e.to_compile_error().into();
    }
    item
}

/// Marks join points for compile-time weaving (AspectJ: the woven code).
///
/// Apply to an `impl` block or a free `fn`. Every method whose signature matches a pointcut
/// of an `#[aspect]` in the same crate gets that advice inlined into its body. Methods
/// nothing matches are unchanged, so `#[advised]` costs nothing where no aspect applies.
#[proc_macro_attribute]
pub fn advised(args: TokenStream, item: TokenStream) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new(Span::call_site(), "#[advised] takes no arguments")
            .to_compile_error()
            .into();
    }
    let (scan, here) = match scan_crate() {
        Ok(s) => s,
        Err(e) => {
            return syn::Error::new(Span::call_site(), e)
                .to_compile_error()
                .into();
        }
    };
    let aop = aop_path();
    let krate = std::env::var("CARGO_CRATE_NAME").unwrap_or_else(|_| "crate".into());
    let module_for = |name: &str| -> Vec<String> {
        scan.advised
            .iter()
            .find(|(f, _, n)| n == name && here.as_ref().is_none_or(|h| h == f))
            .or_else(|| scan.advised.iter().find(|(_, _, n)| n == name))
            .map(|(_, m, _)| m.clone())
            .unwrap_or_else(|| vec![krate.clone()])
    };
    if let Ok(mut imp) = syn::parse::<ItemImpl>(item.clone()) {
        let ty = self_ty_name(&imp.self_ty);
        let modp = module_for(&ty);
        let mut type_ann: Vec<String> = imp.attrs.iter().map(attr_full_path).collect();
        if let Some(st) = scan
            .structs
            .iter()
            .find(|(m, n, _, _)| *n == ty && *m == modp)
        {
            type_ann.extend(st.2.iter().cloned());
        }
        for it in &mut imp.items {
            let ImplItem::Fn(f) = it else { continue };
            let m = signature_of(&f.sig, &f.vis, &f.attrs, &modp, Some(ty.clone()), &type_ann);
            let woven = match matching(&m, f.sig.asyncness.is_some(), &scan) {
                Ok(w) => w,
                Err(e) => {
                    return syn::Error::new(Span::call_site(), e)
                        .to_compile_error()
                        .into();
                }
            };
            if woven.is_empty() {
                continue;
            }
            f.block = weave(&aop, &f.sig, &f.block, &ty, &woven);
            f.attrs.push(syn::parse_quote!(#[allow(
                clippy::needless_return,
                clippy::redundant_closure_call,
                clippy::diverging_sub_expression,
                clippy::let_unit_value,
                clippy::unit_arg
            )]));
        }
        return quote!(#imp).into();
    }
    match syn::parse::<ItemFn>(item) {
        Ok(mut f) => {
            let modp = module_for(&f.sig.ident.to_string());
            let m = signature_of(&f.sig, &f.vis, &f.attrs, &modp, None, &[]);
            let woven = match matching(&m, f.sig.asyncness.is_some(), &scan) {
                Ok(w) => w,
                Err(e) => {
                    return syn::Error::new(Span::call_site(), e)
                        .to_compile_error()
                        .into();
                }
            };
            if !woven.is_empty() {
                *f.block = weave(&aop, &f.sig, &f.block, "", &woven);
                f.attrs.push(syn::parse_quote!(#[allow(
                    clippy::needless_return,
                    clippy::redundant_closure_call,
                    clippy::diverging_sub_expression,
                    clippy::let_unit_value,
                    clippy::unit_arg
                )]));
            }
            quote!(#f).into()
        }
        Err(_) => syn::Error::new(
            Span::call_site(),
            "#[advised] applies to an impl block or a free fn",
        )
        .to_compile_error()
        .into(),
    }
}
