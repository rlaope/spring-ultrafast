//! Attribute macros for the DI container: `#[component]`, `#[service]`, `#[repository]`,
//! `#[controller]`, `#[configuration]` + `#[bean]`, `#[application]`, and the helper attributes
//! `#[primary]`, `#[qualifier]`, `#[lazy]`, `#[fallback]`, `#[scope]`, `#[depends_on]`,
//! `#[order]`, `#[priority]`, `#[post_construct]`, `#[pre_destroy]`; plus the environment and
//! event attributes `#[value]`, `#[profile]`, `#[configuration_properties]`, `#[event_listener]`.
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
helper!(
    /// Spring: `@Profile("dev")`: the bean is registered only when the profile expressions match
    /// the active profiles (`"dev"`, `"!prod"`, `"a & (b | c)"`; several = any). Use on a
    /// component struct or a `#[bean]` method.
    profile
);

/// Spring: `@Value("${key:default}")`. Only valid on a field of a component struct or on a
/// `#[bean]` method parameter, where the stereotype macro consumes it. The placeholder is
/// resolved against the `Environment` and converted with the conversion service to the field
/// type (`T`, `Option<T>` = empty is `None`, `Vec<T>` = comma-separated). A missing key without
/// a default fails startup with `IllegalArgumentException: Could not resolve placeholder`.
#[proc_macro_attribute]
pub fn value(_args: TokenStream, item: TokenStream) -> TokenStream {
    misplaced(
        "value",
        "a field of a #[component] struct or a #[bean] method parameter",
        item,
    )
}

/// Spring: `@EventListener`. Only valid on a `&self` method inside a `#[component] impl` block:
/// `fn on(&self, event: &MyEvent)` (sync or `async fn`, returning `()` or `Result<(), E>`).
/// `#[order(n)]` on the method orders it among listeners.
#[proc_macro_attribute]
pub fn event_listener(_args: TokenStream, item: TokenStream) -> TokenStream {
    misplaced(
        "event_listener",
        "a method inside a `#[component] impl` block",
        item,
    )
}

/// Spring Boot: `@ConfigurationProperties(prefix = "app")` on a struct: registers a bean bound
/// from every property under `app.` with serde (relaxed names: `max-size` binds `max_size`).
/// `Deserialize` is derived unless the struct already derives it. Options: `prefix = ".."`,
/// `name = ".."` (bean name).
#[proc_macro_attribute]
pub fn configuration_properties(args: TokenStream, item: TokenStream) -> TokenStream {
    component::configuration_properties(args.into(), item.into()).into()
}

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
                    | "configuration_properties"
            ) || !is_builtin_attr(&n) && !is_helper_attr(&n)
        })
    });
    if !has_stereo {
        let msg = format!(
            "#[{name}] needs a stereotype attribute (#[component], #[service], #[repository], #[controller], #[configuration] or a stereotype macro from another crate) on the same item"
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

/// Attributes that never act as a stereotype (compiler built-ins and common derives' helpers).
/// Any other attribute next to a helper is assumed to be a stereotype macro from another crate
/// (e.g. `#[rest_controller]` from a web crate) that expands to `#[component(..)]`.
fn is_builtin_attr(n: &str) -> bool {
    matches!(
        n,
        "derive"
            | "doc"
            | "cfg"
            | "cfg_attr"
            | "allow"
            | "warn"
            | "deny"
            | "forbid"
            | "expect"
            | "must_use"
            | "repr"
            | "non_exhaustive"
            | "deprecated"
            | "serde"
            | "default"
            | "inline"
            | "cold"
            | "track_caller"
    )
}

fn is_helper_attr(n: &str) -> bool {
    matches!(
        n,
        "primary"
            | "lazy"
            | "fallback"
            | "scope"
            | "qualifier"
            | "depends_on"
            | "order"
            | "priority"
            | "profile"
            | "bean"
    )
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
    let embedded = embedded_config();
    quote! {
        #s
        #errors
        impl #cx::Application for #ident {
            const BASE_MODULE: &'static str = ::core::module_path!();
            const EMBEDDED_CONFIG: &'static [(&'static str, &'static str)] = &[#(#embedded),*];
        }
    }
    .into()
}

/// `(name, include_str!(path))` for every `application*.yml|yaml|properties` in the calling
/// crate's `resources/` directory (Spring Boot: `src/main/resources`). `include_str!` makes
/// cargo rebuild when a file changes.
fn embedded_config() -> Vec<proc_macro2::TokenStream> {
    let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        return Vec::new();
    };
    let res = std::path::Path::new(&dir).join("resources");
    let Ok(rd) = std::fs::read_dir(&res) else {
        return Vec::new();
    };
    let mut files: Vec<(String, String)> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let ok = name.starts_with("application")
                && [".yml", ".yaml", ".properties"]
                    .iter()
                    .any(|x| name.ends_with(x));
            ok.then(|| (name, e.path().to_string_lossy().into_owned()))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|(n, p)| quote!((#n, ::core::include_str!(#p))))
        .collect()
}

#[rustversion::since(1.88)]
fn source_file() -> Option<std::path::PathBuf> {
    proc_macro::Span::call_site().local_file()
}

#[rustversion::before(1.88)]
fn source_file() -> Option<std::path::PathBuf> {
    None
}
