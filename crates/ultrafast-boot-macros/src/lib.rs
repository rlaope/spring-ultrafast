//! Native Spring Boot metadata macros.
#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use quote::quote;
use syn::{
    DeriveInput, Expr, ExprLit, ItemFn, Lit, Meta, Path, Result, Token, parse_macro_input,
    parse_quote, punctuated::Punctuated,
};

/// Turn a function that supplies bean definitions into a compile-time configuration descriptor.
/// Import it explicitly into the app's plan (so link order cannot affect selection).
#[proc_macro_attribute]
pub fn auto_configuration(attr: TokenStream, item: TokenStream) -> TokenStream {
    let meta = parse_macro_input!(attr with Punctuated::<Meta, Token![,]>::parse_terminated);
    let item = parse_macro_input!(item as ItemFn);
    expand_auto(meta, item)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_auto(
    meta: Punctuated<Meta, Token![,]>,
    item: ItemFn,
) -> Result<proc_macro2::TokenStream> {
    let ItemFn {
        attrs,
        vis,
        sig,
        block,
    } = item;
    if sig.asyncness.is_some()
        || sig.unsafety.is_some()
        || sig.constness.is_some()
        || sig.abi.is_some()
        || !sig.generics.params.is_empty()
        || !sig.inputs.is_empty()
    {
        return Err(syn::Error::new_spanned(
            sig,
            "auto-configuration must be a safe, synchronous, zero-argument function",
        ));
    }
    let ident = sig.ident;
    let output = sig.output;
    let mut boot: Path = parse_quote!(::ultrafast_boot);
    let mut name = quote!(concat!(module_path!(), "::", stringify!(#ident)));
    let mut modifiers = Vec::new();
    for arg in meta {
        match arg {
            Meta::NameValue(m) if m.path.is_ident("name") => {
                let name_lit = string_literal(&m.value)?;
                name = quote!(#name_lit);
            }
            Meta::NameValue(m) if m.path.is_ident("boot_path") => {
                let Expr::Path(path) = m.value else {
                    return Err(syn::Error::new_spanned(m, "boot_path must be a Rust path"));
                };
                boot = path.path;
            }
            Meta::NameValue(m) if m.path.is_ident("order") => {
                let value = m.value;
                modifiers.push(quote!(.order(#value)));
            }
            Meta::List(m)
                if m.path.is_ident("before")
                    || m.path.is_ident("after")
                    || m.path.is_ident("when") =>
            {
                let arg = m.parse_args::<Expr>()?;
                let method = m.path.get_ident();
                modifiers.push(quote!(.#method(#arg)));
            }
            other => {
                return Err(syn::Error::new_spanned(
                    other,
                    "expected name, boot_path, order, before(...), after(...) or when(...)",
                ));
            }
        }
    }
    Ok(quote! {
        #(#attrs)*
        #vis fn #ident() -> #boot::AutoConfiguration {
            fn define() #output #block
            #boot::AutoConfiguration::new(#name, define) #(#modifiers)*
        }
    })
}

/// Bind a serde type declared with `#[boot(prefix = "...", validate = path)]`.
/// The validation function is optional and returns `Result<(), String>`.
#[proc_macro_derive(ConfigurationProperties, attributes(boot))]
pub fn configuration_properties(item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as DeriveInput);
    expand_properties(item)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_properties(item: DeriveInput) -> Result<proc_macro2::TokenStream> {
    let mut prefix = None;
    let mut validate = None;
    let mut boot: Path = parse_quote!(::ultrafast_boot);
    for attr in item
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("boot"))
    {
        attr.parse_nested_meta(|arg| {
            if arg.path.is_ident("prefix") {
                if prefix.is_some() {
                    return Err(arg.error("duplicate prefix"));
                }
                prefix = Some(arg.value()?.parse::<syn::LitStr>()?);
            } else if arg.path.is_ident("validate") {
                if validate.is_some() {
                    return Err(arg.error("duplicate validate"));
                }
                validate = Some(arg.value()?.parse::<Path>()?);
            } else if arg.path.is_ident("boot_path") {
                boot = arg.value()?.parse::<Path>()?;
            } else {
                return Err(arg.error("expected prefix, validate or boot_path"));
            }
            Ok(())
        })?;
    }
    let ident = item.ident;
    let prefix = prefix
        .ok_or_else(|| syn::Error::new_spanned(&ident, "missing #[boot(prefix = \"...\")]"))?;
    if !prefix.value().is_empty()
        && !prefix.value().split('.').all(|part| {
            part.starts_with(|ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit())
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        })
    {
        return Err(syn::Error::new_spanned(
            prefix,
            "property prefix must be lowercase kebab-case",
        ));
    }
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    let validate = validate.map(|path| {
        quote! {
            fn validate(&self) -> ::core::result::Result<(), ::std::string::String> { #path(self) }
        }
    });
    Ok(quote! {
        impl #impl_generics #boot::ConfigurationProperties for #ident #ty_generics #where_clause {
            const PREFIX: &'static str = #prefix;
            #validate
        }
    })
}

fn string_literal(expr: &Expr) -> Result<&syn::LitStr> {
    if let Expr::Lit(ExprLit {
        lit: Lit::Str(s), ..
    }) = expr
    {
        Ok(s)
    } else {
        Err(syn::Error::new_spanned(expr, "expected a string literal"))
    }
}
