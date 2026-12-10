//! Shared parsing helpers: crate path, bean names, options, injection points.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, GenericArgument, LitStr, PathArguments, Token, Type};

/// Path to the context crate as seen from the calling crate: `::ultrafast::context` when the
/// caller depends on the facade, else `::ultrafast_context`.
pub fn context_path() -> TokenStream {
    use proc_macro_crate::{FoundCrate, crate_name};
    if let Ok(found) = crate_name("spring-ultrafast")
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
        return match found {
            FoundCrate::Itself => quote!(::ultrafast::context),
            FoundCrate::Name(n) => {
                let id = format_ident!("{}", n);
                quote!(::#id::context)
            }
        };
    }
    match crate_name("ultrafast-context") {
        Ok(FoundCrate::Name(n)) => {
            let id = format_ident!("{}", n);
            quote!(::#id)
        }
        // `Itself` covers the context crate's own integration tests and examples, which see the
        // library as an extern crate.
        _ => quote!(::ultrafast_context),
    }
}

/// Spring's `AnnotationBeanNameGenerator` (`Introspector.decapitalize` of the simple name):
/// `UserService` -> `userService`, `URLService` stays `URLService`.
pub fn default_bean_name(type_name: &str) -> String {
    let mut chars = type_name.chars();
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) if a.is_uppercase() && b.is_uppercase() => type_name.to_string(),
        (Some(a), _) => {
            let mut s: String = a.to_lowercase().collect();
            s.push_str(&type_name[a.len_utf8()..]);
            s
        }
        _ => type_name.to_string(),
    }
}

/// `snake_case` -> `camelCase` (used to match field names against bean names).
pub fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in s.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// Bean options from the main attribute arguments and helper attributes.
#[derive(Default)]
pub struct BeanOpts {
    pub name: Option<String>,
    pub provides: Vec<Type>,
    pub stereotypes: Vec<String>,
    pub aliases: Vec<String>,
    pub primary: bool,
    pub lazy: bool,
    pub fallback: bool,
    pub scope: Option<String>,
    pub qualifiers: Vec<String>,
    pub depends_on: Vec<String>,
    pub order: Option<Expr>,
    pub priority: Option<Expr>,
    pub init: Option<String>,
    pub destroy: Option<String>,
    pub autowire_candidate: bool,
    pub default_candidate: bool,
    pub profiles: Vec<String>,
}

fn lit_list(input: ParseStream) -> syn::Result<Vec<String>> {
    let content;
    syn::parenthesized!(content in input);
    let list = Punctuated::<LitStr, Token![,]>::parse_terminated(&content)?;
    Ok(list.into_iter().map(|l| l.value()).collect())
}

fn bool_value(meta: &syn::meta::ParseNestedMeta) -> syn::Result<bool> {
    if meta.input.peek(Token![=]) {
        let b: syn::LitBool = meta.value()?.parse()?;
        Ok(b.value)
    } else {
        Ok(true)
    }
}

impl BeanOpts {
    pub fn new() -> Self {
        BeanOpts {
            autowire_candidate: true,
            default_candidate: true,
            ..Default::default()
        }
    }

    /// Parses `"name"` or `name = "x", provides(dyn A, B), stereotype = "s", alias("a"), ...`.
    pub fn parse_args(&mut self, args: TokenStream) -> syn::Result<()> {
        if args.is_empty() {
            return Ok(());
        }
        // A leading string literal is the bean name: `"x"` or `"x", provides(..)`.
        let mut args = args;
        let mut iter = args.clone().into_iter();
        if let Some(proc_macro2::TokenTree::Literal(l)) = iter.next() {
            let lit: LitStr = syn::parse2(proc_macro2::TokenTree::Literal(l).into())?;
            self.name = Some(lit.value());
            match iter.next() {
                None => return Ok(()),
                Some(proc_macro2::TokenTree::Punct(p)) if p.as_char() == ',' => {
                    args = iter.collect();
                }
                Some(t) => {
                    return Err(syn::Error::new(
                        t.span(),
                        "expected `,` after the bean name",
                    ));
                }
            }
        }
        let parser = syn::meta::parser(|meta| {
            let key = meta
                .path
                .get_ident()
                .map(|i| i.to_string())
                .unwrap_or_default();
            match key.as_str() {
                "name" | "value" => {
                    self.name = Some(meta.value()?.parse::<LitStr>()?.value());
                }
                "provides" => {
                    let content;
                    syn::parenthesized!(content in meta.input);
                    let list = Punctuated::<Type, Token![,]>::parse_terminated(&content)?;
                    self.provides.extend(list);
                }
                "stereotype" => {
                    self.stereotypes
                        .push(meta.value()?.parse::<LitStr>()?.value());
                }
                "alias" => self.aliases.extend(lit_list(meta.input)?),
                "init" => self.init = Some(meta.value()?.parse::<LitStr>()?.value()),
                "destroy" => self.destroy = Some(meta.value()?.parse::<LitStr>()?.value()),
                "autowire_candidate" => self.autowire_candidate = bool_value(&meta)?,
                "default_candidate" => self.default_candidate = bool_value(&meta)?,
                "primary" => self.primary = bool_value(&meta)?,
                "lazy" => self.lazy = bool_value(&meta)?,
                _ => {
                    return Err(meta.error(
                        "unknown argument; expected one of: name, provides(..), stereotype, alias(..), init, destroy, autowire_candidate, default_candidate, primary, lazy",
                    ));
                }
            }
            Ok(())
        });
        syn::parse::Parser::parse2(parser, args)
    }

    /// Consumes helper attributes (`#[primary]`, `#[lazy]`, `#[fallback]`, `#[scope("..")]`,
    /// `#[qualifier("..")]`, `#[depends_on("..")]`, `#[order(n)]`, `#[priority(n)]`) from `attrs`.
    pub fn take_helpers(&mut self, attrs: &mut Vec<Attribute>) -> syn::Result<()> {
        let mut err: Option<syn::Error> = None;
        attrs.retain(|a| {
            let Some(name) = attr_name(a) else {
                return true;
            };
            let r = match name.as_str() {
                "primary" => flag(a).map(|v| self.primary = v),
                "lazy" => flag(a).map(|v| self.lazy = v),
                "fallback" => flag(a).map(|v| self.fallback = v),
                "scope" => a
                    .parse_args::<LitStr>()
                    .map(|l| self.scope = Some(l.value())),
                "qualifier" => a
                    .parse_args::<LitStr>()
                    .map(|l| self.qualifiers.push(l.value())),
                "depends_on" => a
                    .parse_args_with(Punctuated::<LitStr, Token![,]>::parse_terminated)
                    .map(|l| self.depends_on.extend(l.into_iter().map(|x| x.value()))),
                "order" => a.parse_args::<Expr>().map(|e| self.order = Some(e)),
                "priority" => a.parse_args::<Expr>().map(|e| self.priority = Some(e)),
                "profile" => a
                    .parse_args_with(Punctuated::<LitStr, Token![,]>::parse_terminated)
                    .map(|l| self.profiles.extend(l.into_iter().map(|x| x.value()))),
                _ => return true,
            };
            if let Err(e) = r {
                match &mut err {
                    Some(prev) => prev.combine(e),
                    None => err = Some(e),
                }
            }
            false
        });
        err.map_or(Ok(()), Err)
    }

    /// Extra definition setup that needs the context crate path (profile condition).
    pub fn extension_calls(&self, cx: &TokenStream) -> TokenStream {
        if self.profiles.is_empty() {
            return TokenStream::new();
        }
        let p = &self.profiles;
        quote!(.extension(#cx::ProfileCondition(::std::vec![#(#p),*])))
    }

    /// Builder calls for the flags.
    pub fn builder_calls(&self) -> TokenStream {
        let mut t = TokenStream::new();
        if self.primary {
            t.extend(quote!(.primary()));
        }
        if self.lazy {
            t.extend(quote!(.lazy()));
        }
        if self.fallback {
            t.extend(quote!(.fallback()));
        }
        if let Some(s) = &self.scope {
            t.extend(quote!(.scope(#s)));
        }
        for q in &self.qualifiers {
            t.extend(quote!(.qualifier(#q)));
        }
        for d in &self.depends_on {
            t.extend(quote!(.depends_on(#d)));
        }
        for a in &self.aliases {
            t.extend(quote!(.alias(#a)));
        }
        if let Some(o) = &self.order {
            t.extend(quote!(.order(#o)));
        }
        if let Some(p) = &self.priority {
            t.extend(quote!(.priority(#p)));
        }
        if !self.autowire_candidate {
            t.extend(quote!(.autowire_candidate(false)));
        }
        if !self.default_candidate {
            t.extend(quote!(.default_candidate(false)));
        }
        for p in &self.provides {
            t.extend(quote!(.provides::<#p>(|__t| __t)));
        }
        for s in &self.stereotypes {
            t.extend(quote!(.stereotype(#s)));
        }
        t
    }
}

fn flag(a: &Attribute) -> syn::Result<bool> {
    match &a.meta {
        syn::Meta::Path(_) => Ok(true),
        _ => a.parse_args::<syn::LitBool>().map(|b| b.value),
    }
}

/// Last path segment of an attribute (`#[ultrafast::primary]` -> `primary`).
/// The `__uf_` prefix of markers left by helper attributes is stripped.
pub fn attr_name(a: &Attribute) -> Option<String> {
    a.path().segments.last().map(|s| {
        let n = s.ident.to_string();
        n.strip_prefix("__uf_").map(str::to_string).unwrap_or(n)
    })
}

/// How a field or parameter is injected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Required,
    Optional,
    Collection,
    Provider,
}

fn last_seg(ty: &Type) -> Option<&syn::PathSegment> {
    match ty {
        Type::Path(p) if p.qself.is_none() => p.path.segments.last(),
        _ => None,
    }
}

fn first_type_arg(seg: &syn::PathSegment) -> Option<&Type> {
    match &seg.arguments {
        PathArguments::AngleBracketed(a) => a.args.iter().find_map(|g| match g {
            GenericArgument::Type(t) => Some(t),
            _ => None,
        }),
        _ => None,
    }
}

/// `Arc<T>` -> `T`.
pub fn arc_inner(ty: &Type) -> Option<&Type> {
    let seg = last_seg(ty)?;
    if seg.ident == "Arc" {
        first_type_arg(seg)
    } else {
        None
    }
}

/// Classifies an injectable type and returns the bean type `T` it asks for.
pub fn classify(ty: &Type) -> Option<(Kind, &Type)> {
    let seg = last_seg(ty)?;
    match seg.ident.to_string().as_str() {
        "Arc" => first_type_arg(seg).map(|t| (Kind::Required, t)),
        "Option" => first_type_arg(seg)
            .and_then(arc_inner)
            .map(|t| (Kind::Optional, t)),
        "Vec" => first_type_arg(seg)
            .and_then(arc_inner)
            .map(|t| (Kind::Collection, t)),
        "ObjectProvider" => first_type_arg(seg).map(|t| (Kind::Provider, t)),
        _ => None,
    }
}

/// Field/parameter attributes: `#[qualifier("x")]`, `#[default]` / `#[default(expr)]`,
/// `#[value("${key:default}")]`.
#[derive(Default)]
pub struct PointOpts {
    pub qualifier: Option<String>,
    pub default: Option<Option<Expr>>,
    pub value: Option<LitStr>,
}

pub fn take_point_opts(attrs: &mut Vec<Attribute>) -> syn::Result<PointOpts> {
    let mut o = PointOpts::default();
    let mut err = None;
    attrs.retain(|a| match attr_name(a).as_deref() {
        Some("qualifier") => {
            match a.parse_args::<LitStr>() {
                Ok(l) => o.qualifier = Some(l.value()),
                Err(e) => err = Some(e),
            }
            false
        }
        Some("value") => {
            match a.parse_args::<LitStr>() {
                Ok(l) => o.value = Some(l),
                Err(e) => err = Some(e),
            }
            false
        }
        Some("default") => {
            match &a.meta {
                syn::Meta::Path(_) => o.default = Some(None),
                _ => match a.parse_args::<Expr>() {
                    Ok(e) => o.default = Some(Some(e)),
                    Err(e) => err = Some(e),
                },
            }
            false
        }
        _ => true,
    });
    err.map_or(Ok(o), Err)
}

/// Normalized type key used by the compile-time graph check: last path segment plus generic
/// arguments, `dyn A + Send` -> `dyn A`.
pub fn type_key(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(p) if p.qself.is_none() => {
            let seg = p.path.segments.last()?;
            let mut s = seg.ident.to_string();
            if let PathArguments::AngleBracketed(a) = &seg.arguments {
                let inner: Vec<String> = a
                    .args
                    .iter()
                    .map(|g| match g {
                        GenericArgument::Type(t) => type_key(t).unwrap_or_else(|| "?".into()),
                        _ => "?".into(),
                    })
                    .collect();
                s.push('<');
                s.push_str(&inner.join(","));
                s.push('>');
            }
            Some(s)
        }
        Type::TraitObject(t) => t.bounds.iter().find_map(|b| match b {
            syn::TypeParamBound::Trait(tb) => {
                tb.path.segments.last().map(|s| format!("dyn {}", s.ident))
            }
            _ => None,
        }),
        Type::Paren(p) => type_key(&p.elem),
        Type::Group(g) => type_key(&g.elem),
        _ => None,
    }
}

/// Parses `#[application(skip_graph_check)]` arguments.
pub struct AppArgs {
    pub skip_graph_check: bool,
}

impl Parse for AppArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut a = AppArgs {
            skip_graph_check: false,
        };
        let list = Punctuated::<syn::Ident, Token![,]>::parse_terminated(input)?;
        for id in list {
            if id == "skip_graph_check" {
                a.skip_graph_check = true;
            } else {
                return Err(syn::Error::new(
                    id.span(),
                    "unknown argument; expected `skip_graph_check`",
                ));
            }
        }
        Ok(a)
    }
}
