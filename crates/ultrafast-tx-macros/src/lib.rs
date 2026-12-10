//! `#[transactional]`: Spring's `@Transactional` as an attribute macro.
//!
//! The macro rewrites the method body in place (no proxy): the body runs inside
//! `ultrafast_tx::__private::__transactional`, which begins/joins a transaction, commits
//! on `Ok`, applies the rollback rules on `Err`, and rolls back on panic. Because the body
//! itself is wrapped, self-invocation (`self.other_tx_method()`) is transactional too,
//! unlike Spring's proxy mode.
//!
//! On an `impl` block it applies to every `pub async fn` in the block (Spring: class-level
//! `@Transactional` in AspectJ mode covers public methods); a method's own
//! `#[transactional(...)]` overrides the block's attribute.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Expr, ExprLit, ImplItem, ItemFn, ItemImpl, Lit, LitStr, Meta, ReturnType, Token,
    Type, Visibility,
};

/// Path to `ultrafast-tx` from the calling crate.
fn tx_path() -> TokenStream2 {
    use proc_macro_crate::{FoundCrate, crate_name};
    match crate_name("ultrafast-tx") {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            return quote!(::#id);
        }
        Ok(FoundCrate::Itself) => return quote!(::ultrafast_tx),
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
            quote!(::#id::tx)
        }
        _ => quote!(::ultrafast_tx),
    }
}

#[derive(Default, Clone)]
struct TxArgs {
    propagation: Option<String>,
    isolation: Option<String>,
    timeout: Option<i32>,
    read_only: bool,
    manager: Option<String>,
    labels: Vec<String>,
    rules: Vec<(bool, Rule)>,
}

#[derive(Clone)]
enum Rule {
    Type(Type),
    Pattern(String),
}

const PROPAGATIONS: &[(&str, &str)] = &[
    ("REQUIRED", "Required"),
    ("SUPPORTS", "Supports"),
    ("MANDATORY", "Mandatory"),
    ("REQUIRES_NEW", "RequiresNew"),
    ("NOT_SUPPORTED", "NotSupported"),
    ("NEVER", "Never"),
    ("NESTED", "Nested"),
];

const ISOLATIONS: &[(&str, &str)] = &[
    ("DEFAULT", "Default"),
    ("READ_UNCOMMITTED", "ReadUncommitted"),
    ("READ_COMMITTED", "ReadCommitted"),
    ("REPEATABLE_READ", "RepeatableRead"),
    ("SERIALIZABLE", "Serializable"),
];

fn enum_value(e: &Expr, table: &[(&str, &str)], prefix: &str, what: &str) -> syn::Result<String> {
    let raw = match e {
        Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) => s.value(),
        Expr::Path(p) => p
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default(),
        _ => {
            return Err(syn::Error::new_spanned(
                e,
                format!("expected a {what} name"),
            ));
        }
    };
    let key = raw.strip_prefix(prefix).unwrap_or(&raw);
    table
        .iter()
        .find(|(c, v)| *c == key || *v == key)
        .map(|(_, v)| v.to_string())
        .ok_or_else(|| {
            let all: Vec<&str> = table.iter().map(|(c, _)| *c).collect();
            syn::Error::new_spanned(
                e,
                format!("unknown {what} `{raw}`; expected one of {all:?}"),
            )
        })
}

fn str_lit(e: &Expr) -> syn::Result<String> {
    match e {
        Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) => Ok(s.value()),
        _ => Err(syn::Error::new_spanned(e, "expected a string literal")),
    }
}

fn parse_rules(
    list: &syn::MetaList,
    rollback: bool,
    by_name: bool,
) -> syn::Result<Vec<(bool, Rule)>> {
    let mut out = Vec::new();
    if by_name {
        let names = list.parse_args_with(Punctuated::<LitStr, Token![,]>::parse_terminated)?;
        for n in names {
            out.push((rollback, Rule::Pattern(n.value())));
        }
        return Ok(out);
    }
    let items = list.parse_args_with(Punctuated::<RuleArg, Token![,]>::parse_terminated)?;
    for r in items {
        out.push((rollback, r.0));
    }
    Ok(out)
}

struct RuleArg(Rule);

impl Parse for RuleArg {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.peek(LitStr) {
            let s: LitStr = input.parse()?;
            Ok(RuleArg(Rule::Pattern(s.value())))
        } else {
            Ok(RuleArg(Rule::Type(input.parse()?)))
        }
    }
}

impl Parse for TxArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut a = TxArgs::default();
        if input.peek(LitStr) {
            let s: LitStr = input.parse()?;
            a.manager = Some(s.value());
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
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
                (Meta::NameValue(nv), "propagation") => {
                    a.propagation = Some(enum_value(
                        &nv.value,
                        PROPAGATIONS,
                        "PROPAGATION_",
                        "propagation",
                    )?)
                }
                (Meta::NameValue(nv), "isolation") => {
                    a.isolation = Some(enum_value(
                        &nv.value,
                        ISOLATIONS,
                        "ISOLATION_",
                        "isolation",
                    )?)
                }
                (Meta::NameValue(nv), "timeout") => match &nv.value {
                    Expr::Lit(ExprLit {
                        lit: Lit::Int(i), ..
                    }) => a.timeout = Some(i.base10_parse()?),
                    Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "timeout must be a positive number of seconds",
                        ));
                    }
                    other => {
                        return Err(syn::Error::new_spanned(
                            other,
                            "expected seconds as an integer",
                        ));
                    }
                },
                (Meta::Path(_), "read_only") => a.read_only = true,
                (Meta::NameValue(nv), "read_only") => match &nv.value {
                    Expr::Lit(ExprLit {
                        lit: Lit::Bool(b), ..
                    }) => a.read_only = b.value,
                    other => return Err(syn::Error::new_spanned(other, "expected true or false")),
                },
                (Meta::NameValue(nv), "transaction_manager" | "value") => {
                    a.manager = Some(str_lit(&nv.value)?)
                }
                (Meta::NameValue(nv), "label") => a.labels.push(str_lit(&nv.value)?),
                (Meta::List(l), "rollback_for") => a.rules.extend(parse_rules(l, true, false)?),
                (Meta::List(l), "no_rollback_for") => a.rules.extend(parse_rules(l, false, false)?),
                (Meta::List(l), "rollback_for_class_name") => {
                    a.rules.extend(parse_rules(l, true, true)?)
                }
                (Meta::List(l), "no_rollback_for_class_name") => {
                    a.rules.extend(parse_rules(l, false, true)?)
                }
                _ => {
                    return Err(syn::Error::new_spanned(
                        &m,
                        "unknown #[transactional] argument; expected propagation, isolation, \
                         timeout, read_only, transaction_manager, label, rollback_for(..), \
                         no_rollback_for(..), rollback_for_class_name(..), \
                         no_rollback_for_class_name(..)",
                    ));
                }
            }
        }
        Ok(a)
    }
}

fn attr_tokens(a: &TxArgs, tx: &TokenStream2, name: &str) -> TokenStream2 {
    let p = format_ident!("{}", a.propagation.as_deref().unwrap_or("Required"));
    let i = format_ident!("{}", a.isolation.as_deref().unwrap_or("Default"));
    let timeout = a.timeout.unwrap_or(-1);
    let read_only = a.read_only;
    let qualifier = match &a.manager {
        Some(m) => quote!(::core::option::Option::Some(::std::string::String::from(#m))),
        None => quote!(::core::option::Option::None),
    };
    let labels = &a.labels;
    let rules = a.rules.iter().map(|(rollback, r)| {
        let base = match r {
            Rule::Type(t) => quote!(#tx::__private::RollbackRule::of::<#t>()),
            Rule::Pattern(p) => quote!(#tx::__private::RollbackRule::pattern(#p)
                .expect("#[transactional]: empty rollback rule pattern")),
        };
        if *rollback {
            base
        } else {
            quote!(#base.no_rollback())
        }
    });
    quote! {
        #tx::__private::TransactionAttribute {
            definition: #tx::__private::TransactionDefinition {
                propagation: #tx::__private::Propagation::#p,
                isolation: #tx::__private::Isolation::#i,
                timeout: #timeout,
                read_only: #read_only,
                name: ::core::option::Option::Some(::std::string::String::from(
                    ::core::concat!(::core::module_path!(), "::", #name)
                )),
            },
            rollback_rules: ::std::vec![#(#rules),*],
            qualifier: #qualifier,
            labels: ::std::vec![#(::std::string::String::from(#labels)),*],
        }
    }
}

fn is_result(ret: &ReturnType) -> bool {
    match ret {
        ReturnType::Type(_, t) => match &**t {
            Type::Path(p) => p
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident.to_string().ends_with("Result")),
            _ => false,
        },
        ReturnType::Default => false,
    }
}

/// Rewrites one async fn body.
fn rewrite(
    attrs: &mut Vec<Attribute>,
    sig: &syn::Signature,
    block: &mut syn::Block,
    args: &TxArgs,
) -> syn::Result<()> {
    if sig.asyncness.is_none() {
        return Err(syn::Error::new_spanned(
            sig.fn_token,
            "#[transactional] requires an `async fn` (transactions run on the async \
             PlatformTransactionManager)",
        ));
    }
    let tx = tx_path();
    let name = sig.ident.to_string();
    let attr = attr_tokens(args, &tx, &name);
    let ret_ty = match &sig.output {
        ReturnType::Type(_, t) => quote!(#t),
        ReturnType::Default => quote!(()),
    };
    let (rollback, on_error) = if is_result(&sig.output) {
        (
            quote! {
                |__uf_r: &#ret_ty| match __uf_r {
                    ::core::result::Result::Ok(_) => false,
                    ::core::result::Result::Err(__uf_e) => {
                        #[allow(unused_imports)]
                        use #tx::__private::{ProbeAny, ProbeAsRef, ProbeDyn, ProbeDynSendSync, ProbeError};
                        __UF_TX_ATTR.rollback_on(&(&&&&#tx::__private::Probe(__uf_e)).thrown())
                    }
                }
            },
            quote!(|__uf_e| ::core::result::Result::Err(::core::convert::From::from(__uf_e))),
        )
    } else {
        (
            quote!(|_: &#ret_ty| false),
            quote!(#tx::__private::__panic_on_error),
        )
    };
    let body = &*block;
    let new_block: syn::Block = syn::parse2(quote! {{
        static __UF_TX_ATTR: #tx::__private::LazyLock<#tx::__private::TransactionAttribute> =
            #tx::__private::LazyLock::new(|| #attr);
        #tx::__private::__transactional(
            &*__UF_TX_ATTR,
            move || async move {
                let __uf_ret: #ret_ty = #body;
                #[allow(unreachable_code)]
                __uf_ret
            },
            #rollback,
            #on_error,
        )
        .await
    }})?;
    *block = new_block;
    attrs.push(
        syn::parse_quote!(#[allow(clippy::needless_return, clippy::diverging_sub_expression)]),
    );
    Ok(())
}

fn tx_attr_args(a: &Attribute) -> Option<syn::Result<TxArgs>> {
    let last = a.path().segments.last()?;
    if last.ident != "transactional" {
        return None;
    }
    Some(match &a.meta {
        Meta::Path(_) => Ok(TxArgs::default()),
        Meta::List(l) => l.parse_args::<TxArgs>(),
        Meta::NameValue(nv) => Err(syn::Error::new_spanned(nv, "use #[transactional(...)]")),
    })
}

/// Spring: `org.springframework.transaction.annotation.Transactional`.
///
/// Arguments (all optional): `propagation = "REQUIRES_NEW"`, `isolation = "SERIALIZABLE"`,
/// `timeout = 5` (seconds), `read_only`, `transaction_manager = "name"` (or a bare string
/// first), `label = ".."`, `rollback_for(ErrType, "NamePattern")`,
/// `no_rollback_for(ErrType)`, `rollback_for_class_name("..")`,
/// `no_rollback_for_class_name("..")`.
///
/// The method must be `async`. If it returns `Result<T, E>`, `E: From<TransactionError>`
/// receives begin/commit failures; otherwise they panic.
#[proc_macro_attribute]
pub fn transactional(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = match syn::parse::<TxArgs>(attr) {
        Ok(a) => a,
        Err(e) => return e.to_compile_error().into(),
    };
    if let Ok(mut f) = syn::parse::<ItemFn>(item.clone()) {
        if let Err(e) = rewrite(&mut f.attrs, &f.sig, &mut f.block, &args) {
            return e.to_compile_error().into();
        }
        return quote!(#f).into();
    }
    match syn::parse::<ItemImpl>(item) {
        Ok(mut imp) => {
            for it in &mut imp.items {
                let ImplItem::Fn(m) = it else { continue };
                let mut own: Option<syn::Result<TxArgs>> = None;
                m.attrs.retain(|a| match tx_attr_args(a) {
                    Some(r) => {
                        own = Some(r);
                        false
                    }
                    None => true,
                });
                let chosen = match own {
                    Some(Ok(a)) => Some(a),
                    Some(Err(e)) => return e.to_compile_error().into(),
                    None if matches!(m.vis, Visibility::Public(_)) && m.sig.asyncness.is_some() => {
                        Some(args.clone())
                    }
                    None => None,
                };
                if let Some(a) = chosen
                    && let Err(e) = rewrite(&mut m.attrs, &m.sig, &mut m.block, &a)
                {
                    return e.to_compile_error().into();
                }
            }
            quote!(#imp).into()
        }
        Err(_) => syn::Error::new(
            Span::call_site(),
            "#[transactional] applies to an async fn or an impl block",
        )
        .to_compile_error()
        .into(),
    }
}
