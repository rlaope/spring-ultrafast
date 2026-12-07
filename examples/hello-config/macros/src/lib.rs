//! Extension point 1 template: a crate-owned stereotype attribute that registers beans.
//!
//! `#[greeter]` expands to `#[::ultrafast::component(provides(dyn crate::plugin::Greeter),
//! stereotype = "greeter")]`. A later crate (e.g. `ultrafast-web-macros` for
//! `#[rest_controller]`) does exactly this with its own trait and stereotype name; the frozen
//! `ultrafast-macros` crate does the registration, injection and lifecycle detection.

use proc_macro::TokenStream;
use quote::quote;

/// Marks a struct as a greeter bean. Arguments are passed through to `#[component]`
/// (e.g. `#[greeter(name = "formal")]`).
#[proc_macro_attribute]
pub fn greeter(args: TokenStream, item: TokenStream) -> TokenStream {
    let args = proc_macro2::TokenStream::from(args);
    let item = proc_macro2::TokenStream::from(item);
    let sep = if args.is_empty() { quote!() } else { quote!(,) };
    quote! {
        #[::ultrafast::component(#args #sep provides(dyn crate::plugin::Greeter), stereotype = "greeter")]
        #item
    }
    .into()
}
