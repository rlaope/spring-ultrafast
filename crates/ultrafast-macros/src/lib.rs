//! Attribute macros for the DI container: `#[component]`, `#[service]`, `#[repository]`,
//! `#[controller]`, `#[configuration]` + `#[bean]`, `#[application]`, and the helper attributes
//! `#[primary]`, `#[qualifier]`, `#[lazy]`, `#[fallback]`, `#[scope]`, `#[depends_on]`,
//! `#[order]`, `#[priority]`, `#[post_construct]`, `#[pre_destroy]`.
//!
//! They replace Spring's classpath scanning and reflection (and absorb
//! `spring-context-indexer` and `spring-instrument`): each component registers itself at link
//! time through `inventory`, and `#[application]` checks the bean graph of its crate at compile
//! time, so missing or ambiguous beans and dependency cycles are compile errors.
//! See `crates/ultrafast-context/DESIGN.md`.

use proc_macro::TokenStream;
use quote::quote;

mod component;
mod graph;
mod util;

/// Spring: `@Component`. On a struct: registers it as a bean; fields of type `Arc<T>`,
/// `Option<Arc<T>>`, `Vec<Arc<T>>` and `ObjectProvider<T>` are injected by type, other fields use
/// `Default` (or `#[default(expr)]`). On an inherent impl block: registers its
/// `#[post_construct]`/`#[pre_destroy]` methods.
///
/// Arguments: `"name"` or `name = "..", provides(dyn Trait, ..), stereotype = "..", alias("..")`,
/// `init = "method"`, `destroy = "method"`, `primary`, `lazy`, `autowire_candidate = false`,
/// `default_candidate = false`.
#[proc_macro_attribute]
pub fn component(args: TokenStream, item: TokenStream) -> TokenStream {
    component::stereotype("component", args.into(), item.into()).into()
}

/// Spring: `@Service` (a `#[component]` with the `service` stereotype).
#[proc_macro_attribute]
pub fn service(args: TokenStream, item: TokenStream) -> TokenStream {
    component::stereotype("service", args.into(), item.into()).into()
}

/// Spring: `@Repository` (a `#[component]` with the `repository` stereotype).
#[proc_macro_attribute]
pub fn repository(args: TokenStream, item: TokenStream) -> TokenStream {
    component::stereotype("repository", args.into(), item.into()).into()
}

/// Spring: `@Controller` (a `#[component]` with the `controller` stereotype).
#[proc_macro_attribute]
pub fn controller(args: TokenStream, item: TokenStream) -> TokenStream {
    component::stereotype("controller", args.into(), item.into()).into()
}

/// Spring: `@Configuration`. On a struct: a component. On an inherent impl block: each
/// `#[bean]` method becomes a bean definition; parameters are injected like fields.
#[proc_macro_attribute]
pub fn configuration(args: TokenStream, item: TokenStream) -> TokenStream {
    component::stereotype("configuration", args.into(), item.into()).into()
}

/// Spring: `@Bean`. Only valid on methods inside a `#[configuration] impl` block, which
/// consumes it. Arguments: as for `#[component]` (`"name"`, `provides(..)`, `alias(..)`, ...).
#[proc_macro_attribute]
pub fn bean(_args: TokenStream, item: TokenStream) -> TokenStream {
    misplaced(
        "bean",
        "a method inside a `#[configuration] impl` block",
        item,
    )
}

/// Spring: `@PostConstruct` (`jakarta.annotation.PostConstruct`). Only valid on a `&self` method
/// inside a `#[component] impl` block (sync or `async fn`).
#[proc_macro_attribute]
pub fn post_construct(_args: TokenStream, item: TokenStream) -> TokenStream {
    misplaced(
        "post_construct",
        "a method inside a `#[component] impl` block",
        item,
    )
}

/// Spring: `@PreDestroy` (`jakarta.annotation.PreDestroy`). Only valid on a `&self` method inside
/// a `#[component] impl` block (sync or `async fn`).
#[proc_macro_attribute]
pub fn pre_destroy(_args: TokenStream, item: TokenStream) -> TokenStream {
    misplaced(
        "pre_destroy",
        "a method inside a `#[component] impl` block",
        item,
    )
}

fn misplaced(name: &str, place: &str, item: TokenStream) -> TokenStream {
    let msg = format!("#[{name}] is only valid on {place}");
    let item = proc_macro2::TokenStream::from(item);
    quote!(::core::compile_error!(#msg); #item).into()
}

macro_rules! helper {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[proc_macro_attribute]
        pub fn $name(args: TokenStream, item: TokenStream) -> TokenStream {
            helper_attr(stringify!($name), args.into(), item.into()).into()
        }
    };
}

helper!(
    /// Spring: `@Primary`. Use on a component struct or a `#[bean]` method.
    primary
);
helper!(
    /// Spring: `@Lazy`: the singleton is created on first use instead of at refresh.
    lazy
);
helper!(
    /// Spring: `@Fallback`: used only when no other candidate exists.
    fallback
);
helper!(
    /// Spring: `@Scope("prototype")` (`"singleton"` is the default; custom scopes must be registered).
    scope
);
helper!(
    /// Spring: `@Qualifier("name")`. On a bean: adds a qualifier. On an injected field or
    /// `#[bean]` parameter: selects the bean with that qualifier or name.
    qualifier
);
helper!(
    /// Spring: `@DependsOn("a", "b")`.
    depends_on
);
helper!(
    /// Spring: `@Order(n)`: position in collection injection (lower first).
    order
);
helper!(
    /// Spring: `@Priority(n)` (`jakarta.annotation.Priority`): ordering and tie-breaking among
    /// candidates (lower wins).
    priority
);

/// A helper attribute written above the stereotype attribute is expanded first; it rewrites
/// itself into an inert marker (`#[__uf_<name>]`) that the stereotype macro consumes.
fn helper_attr(
    name: &str,
    args: proc_macro2::TokenStream,
    item: proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let mut item: syn::Item = match syn::parse2(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error(),
    };
    let attrs = match &mut item {
        syn::Item::Struct(s) => &mut s.attrs,
        syn::Item::Fn(f) => &mut f.attrs,
        _ => {
            let msg = format!("#[{name}] applies to a component struct (or a #[bean] method)");
            return quote!(::core::compile_error!(#msg); #item);
        }
    };
    let has_stereo = attrs.iter().any(|a| {
        util::attr_name(a).is_some_and(|n| {
            matches!(
                n.as_str(),
                "component"
                    | "service"
                    | "repository"
                    | "controller"
                    | "configuration"
                    | "rest_controller"
            )
        })
    });
    if !has_stereo {
        let msg = format!(
            "#[{name}] needs a stereotype attribute (#[component], #[service], #[repository], #[controller], #[configuration]) on the same struct"
        );
        return quote!(::core::compile_error!(#msg); #item);
    }
    let marker = quote::format_ident!("__uf_{}", name);
    let attr: syn::Attribute = if args.is_empty() {
        syn::parse_quote!(#[#marker])
    } else {
        syn::parse_quote!(#[#marker(#args)])
    };
    attrs.push(attr);
    quote!(#item)
}

/// Spring Boot: `@SpringBootApplication` on a unit struct.
///
/// - Implements `Application`, so `ApplicationContext::builder().application::<App>()` and
///   `run::<App>()` scan the components declared in this module and below.
/// - Checks the bean graph of this crate at compile time (Rust 1.88+, which can read the
///   macro's source file): missing beans of crate-local types, ambiguous candidates and
///   dependency cycles become compile errors. Place `#[application]` in the crate root file
///   (`main.rs`/`lib.rs`). `#[application(skip_graph_check)]` disables the check.
#[proc_macro_attribute]
pub fn application(args: TokenStream, item: TokenStream) -> TokenStream {
    let args: util::AppArgs = match syn::parse(args) {
        Ok(a) => a,
        Err(e) => return e.to_compile_error().into(),
    };
    let s: syn::ItemStruct = match syn::parse(item) {
        Ok(s) => s,
        Err(e) => return e.to_compile_error().into(),
    };
    let cx = util::context_path();
    let ident = &s.ident;
    let mut errors = proc_macro2::TokenStream::new();
    if !args.skip_graph_check {
        if let Some(root) = source_file() {
            for msg in graph::check(&root) {
                errors.extend(quote!(::core::compile_error!(#msg);));
            }
        }
    }
    quote! {
        #s
        #errors
        impl #cx::Application for #ident {
            const BASE_MODULE: &'static str = ::core::module_path!();
        }
    }
    .into()
}

#[rustversion::since(1.88)]
fn source_file() -> Option<std::path::PathBuf> {
    proc_macro::Span::call_site().local_file()
}

#[rustversion::before(1.88)]
fn source_file() -> Option<std::path::PathBuf> {
    None
}
