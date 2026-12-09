//! Compile-time method security attributes for native Rust adapters.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::{FnArg, Ident, ItemFn, LitStr, Pat, parse_macro_input, parse_quote};
use ultrafast_expression::ast::{Node, NodeKind, Operator};

/// Applies a Spring Security SpEL authorization rule before executing the function body.
/// The function must return a `Result` whose error accepts `SecurityError`.
///
/// A bean expression is rejected before code generation:
///
/// ```compile_fail
/// use ultrafast_security_macros::pre_authorize;
/// #[pre_authorize("@authz.allowed()")]
/// fn action() -> Result<(), std::io::Error> { Ok(()) }
/// ```
#[proc_macro_attribute]
pub fn pre_authorize(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let expression = parse_macro_input!(attribute as LitStr);
    let method = parse_macro_input!(item as ItemFn);
    authorize(expression, method)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Injects a request-scoped `Option<Authentication>` into the selected named parameter.
#[proc_macro_attribute]
pub fn authentication_principal(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let name = parse_macro_input!(attribute as Ident);
    let mut method = parse_macro_input!(item as ItemFn);
    let mut parameter = None;
    let mut kept = syn::punctuated::Punctuated::new();
    for arg in method.sig.inputs {
        if let FnArg::Typed(typed) = &arg
            && let Pat::Ident(pat) = typed.pat.as_ref()
            && pat.ident == name
        {
            parameter = Some(typed.clone());
        } else {
            kept.push(arg);
        }
    }
    let Some(parameter) = parameter else {
        return syn::Error::new(
            name.span(),
            "authentication_principal requires a named parameter",
        )
        .into_compile_error()
        .into();
    };
    method.sig.inputs = kept;
    let pat = parameter.pat;
    let ty = parameter.ty;
    method.block.stmts.insert(0, parse_quote!(let #pat: #ty = ::ultrafast_security::SecurityContextHolder::authentication();));
    quote!(#method).into()
}

fn authorize(spel: LitStr, mut method: ItemFn) -> syn::Result<proc_macro2::TokenStream> {
    let parsed = ultrafast_expression::parse(&spel.value())
        .map_err(|e| unsupported(spel.span(), &format!("PreAuthorize SpEL: {e}")))?;
    let mut variables = BTreeSet::new();
    analyze(parsed.ast(), true, &mut variables).map_err(|what| unsupported(spel.span(), what))?;
    let mut parameters = BTreeMap::new();
    let mut index = 0;
    for parameter in &method.sig.inputs {
        if let FnArg::Typed(typed) = parameter {
            if let Pat::Ident(name) = typed.pat.as_ref() {
                parameters.insert(name.ident.to_string(), name.ident.clone());
                parameters
                    .entry(format!("p{index}"))
                    .or_insert_with(|| name.ident.clone());
                parameters
                    .entry(format!("a{index}"))
                    .or_insert_with(|| name.ident.clone());
            }
            index += 1;
        }
    }
    let entries = variables
        .into_iter()
        .map(|variable| {
            let ident = parameters.get(&variable).ok_or_else(|| {
                unsupported(spel.span(), &format!("PreAuthorize variable #{variable}"))
            })?;
            Ok(quote!((#variable, ::ultrafast_security::method_argument(&#ident))))
        })
        .collect::<syn::Result<Vec<_>>>()?;
    method.block.stmts.insert(0, parse_quote! {
        {
            static __ULTRAFAST_PRE_AUTHORIZE: ::std::sync::OnceLock<
                ::core::result::Result<::ultrafast_security::PreAuthorize, ::ultrafast_security::MethodExpressionError>
            > = ::std::sync::OnceLock::new();
            let check = __ULTRAFAST_PRE_AUTHORIZE.get_or_init(|| ::ultrafast_security::PreAuthorize::compile(#spel));
            check.as_ref().map_err(|_| ::ultrafast_security::SecurityError::InvalidExpression)?.check([#(#entries),*])?;
        }
    });
    Ok(quote!(#method))
}

fn analyze(node: &Node, root: bool, variables: &mut BTreeSet<String>) -> Result<(), &'static str> {
    match &node.kind {
        NodeKind::Variable(name) if name != "this" && name != "root" => {
            variables.insert(name.clone());
        }
        NodeKind::Variable(_) => {}
        NodeKind::Property { name, .. }
            if !root || matches!(name.as_str(), "principal" | "authentication") => {}
        NodeKind::Method { name, .. }
            if root
                && match name.as_str() {
                    "permitAll"
                    | "denyAll"
                    | "isAuthenticated"
                    | "isAnonymous"
                    | "isFullyAuthenticated"
                    | "isRememberMe" => node.children.is_empty(),
                    "hasRole" | "hasAuthority" => node.children.len() == 1,
                    "hasAnyRole" | "hasAnyAuthority" => !node.children.is_empty(),
                    _ => false,
                } => {}
        NodeKind::StringLiteral(_)
        | NodeKind::BooleanLiteral(_)
        | NodeKind::IntLiteral(_)
        | NodeKind::LongLiteral(_)
        | NodeKind::RealLiteral(_)
        | NodeKind::FloatLiteral(_)
        | NodeKind::NullLiteral
        | NodeKind::Not
        | NodeKind::Compound
        | NodeKind::Indexer { .. }
        | NodeKind::Op(
            Operator::And
            | Operator::Or
            | Operator::Eq
            | Operator::Ne
            | Operator::Lt
            | Operator::Le
            | Operator::Gt
            | Operator::Ge,
        ) => {}
        _ => {
            return Err(
                "PreAuthorize SpEL construct (only read-only comparisons, properties, indexes and security-root methods are supported)",
            );
        }
    }
    for (index, child) in node.children.iter().enumerate() {
        analyze(
            child,
            !matches!(node.kind, NodeKind::Compound) || (root && index == 0),
            variables,
        )?;
    }
    Ok(())
}

fn unsupported(span: Span, what: &str) -> syn::Error {
    use std::io::{BufRead as _, Read as _};

    let rustc = span.unwrap();
    let line = rustc.line();
    let text = rustc
        .local_file()
        .and_then(|path| {
            let mut source = std::io::BufReader::new(std::fs::File::open(path).ok()?);
            for _ in 1..line {
                if source.skip_until(b'\n').ok()? == 0 {
                    return None;
                }
            }
            let mut text = Vec::new();
            source.take(1_000).read_until(b'\n', &mut text).ok()?;
            let len = std::str::from_utf8(&text).map_or_else(|e| e.valid_up_to(), str::len);
            Some(
                std::str::from_utf8(&text[..len])
                    .ok()?
                    .trim_end_matches(['\r', '\n'])
                    .to_owned(),
            )
        })
        .filter(|text| !text.trim().is_empty())
        .or_else(|| span.source_text());
    let message = format!("UF0103 unsupported {what} at {}:{line}", rustc.file());
    let message = match text {
        Some(text) => format!("{message}\n{}", issue_url(&text)),
        None => message,
    };
    syn::Error::new(span, message)
}

fn issue_url(source_line: &str) -> String {
    use std::fmt::Write as _;
    let mut url = String::from(concat!(
        "https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml",
        "&title=UF0103%20PreAuthorize%20SpEL&fqn=org.springframework.security.access.prepost.PreAuthorize",
        "&uf-code=UF0103&library=application&snippet="
    ));
    for c in source_line.chars() {
        let mut utf8 = [0; 4];
        let bytes = c.encode_utf8(&mut utf8).as_bytes();
        if url.len() + bytes.len() * 3 > 2_000 {
            break;
        }
        for &b in bytes {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                url.push(char::from(b));
            } else {
                let _ = write!(url, "%{b:02X}");
            }
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::issue_url;

    #[test]
    fn pre_authorize_link_preserves_the_exact_source_line() {
        let issue = issue_url("  #[pre_authorize(\"@authz.allowed()\")]");
        assert!(issue.contains("&fqn=org.springframework.security.access.prepost.PreAuthorize"));
        assert!(issue.contains("&uf-code=UF0103&library=application"));
        assert!(
            issue.ends_with(
                "&snippet=%20%20%23%5Bpre_authorize%28%22%40authz.allowed%28%29%22%29%5D"
            )
        );
    }
}
