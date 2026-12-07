//! Code generation for stereotype attributes on structs and impl blocks.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{FnArg, ImplItem, Item, ItemImpl, ItemStruct, Pat, ReturnType, Type};

use crate::util::{
    BeanOpts, arc_inner, attr_name, camel, classify, context_path, default_bean_name,
    take_point_opts,
};

/// Entry point for `#[component]`, `#[service]`, `#[repository]`, `#[controller]`,
/// `#[configuration]` (`stereotype` is the annotation name).
pub fn stereotype(stereotype: &str, args: TokenStream, item: TokenStream) -> TokenStream {
    let item: Item = match syn::parse2(item) {
        Ok(i) => i,
        Err(e) => return e.to_compile_error(),
    };
    let r = match item {
        Item::Struct(s) => component_struct(stereotype, args, s),
        Item::Impl(i) => component_impl(stereotype, i),
        other => Err(syn::Error::new(
            other.span(),
            format!("#[{stereotype}] applies to a struct or to an impl block of a component"),
        )),
    };
    r.unwrap_or_else(|e| e.to_compile_error())
}

fn component_struct(
    stereotype: &str,
    args: TokenStream,
    mut s: ItemStruct,
) -> syn::Result<TokenStream> {
    let cx = context_path();
    let mut opts = BeanOpts::new();
    opts.parse_args(args)?;
    opts.take_helpers(&mut s.attrs)?;
    if !s.generics.params.is_empty() {
        return Err(syn::Error::new(
            s.generics.span(),
            format!(
                "#[{stereotype}] structs cannot be generic: the container needs one concrete type per bean"
            ),
        ));
    }
    let ident = &s.ident;
    let name = opts
        .name
        .clone()
        .unwrap_or_else(|| default_bean_name(&ident.to_string()));

    let mut inits = Vec::new();
    let mut deps = Vec::new();
    let named = matches!(s.fields, syn::Fields::Named(_));
    for (idx, f) in s.fields.iter_mut().enumerate() {
        let po = take_point_opts(&mut f.attrs)?;
        let fname = f.ident.as_ref().map(|i| i.to_string());
        let member = match &f.ident {
            Some(i) => quote!(#i),
            None => {
                let i = syn::Index::from(idx);
                quote!(#i)
            }
        };
        let ty = &f.ty;
        let value = match (&po.default, classify(ty)) {
            _ if po.value.is_some() => {
                let expr = po.value.as_ref().expect("checked");
                value_resolution(&cx, ty, expr)
            }
            (Some(Some(e)), _) => quote!(#e),
            (Some(None), _) | (None, None) => {
                quote_spanned!(ty.span()=> <#ty as ::core::default::Default>::default())
            }
            (None, Some(_)) => {
                let q = match &po.qualifier {
                    Some(q) => quote!(::core::option::Option::Some(#q)),
                    None => quote!(::core::option::Option::None),
                };
                let n = match &fname {
                    Some(n) => quote!(::core::option::Option::Some(#n)),
                    None => quote!(::core::option::Option::None),
                };
                deps.push(
                    quote!(.dependency(<#ty as #cx::__private::Injectable>::dependency(#q, #n))),
                );
                quote_spanned!(ty.span()=> <#ty as #cx::__private::Injectable>::resolve(__bf, #q, #n)?)
            }
        };
        inits.push(quote!(#member: #value));
    }
    let construct = if named || s.fields.is_empty() {
        if matches!(s.fields, syn::Fields::Unit) {
            quote!(#ident)
        } else {
            quote!(#ident { #(#inits),* })
        }
    } else {
        quote!(#ident { #(#inits),* })
    };

    let calls = opts.builder_calls();
    let ext_calls = opts.extension_calls(&cx);
    let stereo = stereotype.to_string();
    let extra_stereo = if stereotype == "component" {
        quote!()
    } else {
        quote!(.stereotype("component"))
    };
    let custom_init = opts.init.as_ref().map(|m| {
        let m = format_ident!("{}", m);
        quote!(__b = __b.init(#cx::__private::Callback::sync::<#ident>(|__t| #cx::__private::IntoCallbackResult::into_callback_result(#ident::#m(__t))));)
    });
    let custom_destroy = opts.destroy.as_ref().map(|m| {
        let m = format_ident!("{}", m);
        quote!(__b = __b.destroy(#cx::__private::Callback::sync::<#ident>(|__t| #cx::__private::IntoCallbackResult::into_callback_result(#ident::#m(__t))));)
    });

    Ok(quote! {
        #s

        const _: () = {
            #[allow(unused_imports)]
            use #cx::__private::{
                InitFallback as _, InitSpecific as _, DestroyFallback as _, DestroySpecific as _,
                AwareFallback as _, AwareSpecific as _, OrderFallback as _, OrderedSpecific as _,
                PriorityOrderedSpecific as _, LifecycleMethodsFallback as _,
                LifecycleMethodsSpecific as _, BeanMethodsFallback as _, BeanMethodsSpecific as _,
                LifecycleFallback as _, LifecycleSpecific as _, SmartLifecycleSpecific as _,
                ListenerMethodsFallback as _, ListenerMethodsSpecific as _,
            };

            impl #cx::Component for #ident {
                fn definitions() -> ::std::vec::Vec<#cx::BeanDefinition> {
                    let __probe = #cx::__private::Probe::<#ident>::new();
                    let (__post, __pre) = (&__probe).lifecycle_methods();
                    let mut __b = #cx::BeanDefinition::builder::<#ident>(#name)
                        .factory(|__bf: &#cx::DefaultListableBeanFactory| {
                            ::core::result::Result::Ok(::std::sync::Arc::new(#construct))
                        })
                        .stereotype(#stereo)
                        #extra_stereo
                        #(#deps)*
                        #calls
                        #ext_calls
                        .source(::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ident)));
                    if let ::core::option::Option::Some(__h) = (&__probe).aware_hook() {
                        __b = __b.aware(move |__t, __n| __h(__t, __n));
                    }
                    for __c in __post {
                        __b = __b.init(__c);
                    }
                    if let ::core::option::Option::Some(__c) = (&__probe).init_callback() {
                        __b = __b.init(__c);
                    }
                    #custom_init
                    for __c in __pre {
                        __b = __b.destroy(__c);
                    }
                    if let ::core::option::Option::Some(__c) = (&__probe).destroy_callback() {
                        __b = __b.destroy(__c);
                    }
                    #custom_destroy
                    if let ::core::option::Option::Some(__f) = (&&&__probe).order_fn() {
                        __b = __b.extension(#cx::__private::InstanceOrder::new::<#ident>(__f));
                    }
                    let mut __def = __b.build();
                    if let ::core::option::Option::Some(__l) =
                        (&&&#cx::__private::LifecycleProbe::<#ident>::new()).lifecycle()
                    {
                        __l.attach(&mut __def);
                    }
                    (&#cx::__private::ListenerProbe::<#ident>::new())
                        .event_listeners()
                        .attach(&mut __def);
                    let mut __out = ::std::vec![__def];
                    __out.extend((&__probe).bean_methods());
                    __out
                }
            }

            #cx::__private::inventory::submit! {
                #cx::ComponentRegistration {
                    type_path: ::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ident)),
                    module: ::core::module_path!(),
                    define: <#ident as #cx::Component>::definitions,
                }
            }
        };
    })
}

/// `#[value("${..}")]` on a field or `#[bean]` parameter of type `T`, `Option<T>` or `Vec<T>`.
fn value_resolution(cx: &TokenStream, ty: &Type, expr: &syn::LitStr) -> TokenStream {
    let inner = |name: &str| -> Option<&Type> {
        let Type::Path(p) = ty else { return None };
        let seg = p.path.segments.last()?;
        if seg.ident != name {
            return None;
        }
        match &seg.arguments {
            syn::PathArguments::AngleBracketed(a) => a.args.iter().find_map(|g| match g {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            }),
            _ => None,
        }
    };
    if let Some(t) = inner("Option") {
        quote_spanned!(ty.span()=> #cx::__private::resolve_value_opt::<#t>(__bf, #expr)?)
    } else if let Some(t) = inner("Vec") {
        quote_spanned!(ty.span()=> #cx::__private::resolve_value_vec::<#t>(__bf, #expr)?)
    } else {
        quote_spanned!(ty.span()=> #cx::__private::resolve_value::<#ty>(__bf, #expr)?)
    }
}

/// `#[component] impl X { #[post_construct] fn a(&self) ... }` and
/// `#[configuration] impl Cfg { #[bean] fn x(&self, d: Arc<D>) -> T ... }`.
fn component_impl(stereotype: &str, mut imp: ItemImpl) -> syn::Result<TokenStream> {
    let cx = context_path();
    if imp.trait_.is_some() {
        return Err(syn::Error::new(
            imp.span(),
            format!(
                "#[{stereotype}] on an impl block expects an inherent impl (`impl MyType {{ .. }}`)"
            ),
        ));
    }
    let self_ty = imp.self_ty.clone();
    let mut post = Vec::new();
    let mut pre = Vec::new();
    let mut beans = Vec::new();
    let mut listeners = Vec::new();
    for it in imp.items.iter_mut() {
        let ImplItem::Fn(f) = it else { continue };
        let mut is_post = false;
        let mut is_pre = false;
        let mut bean_args: Option<TokenStream> = None;
        let mut listener_order: Option<Option<syn::Expr>> = None;
        let mut method_order: Option<syn::Expr> = None;
        let mut errs: Vec<syn::Error> = Vec::new();
        f.attrs.retain(|a| match attr_name(a).as_deref() {
            Some("event_listener") => {
                listener_order = Some(None);
                false
            }
            Some("post_construct") => {
                is_post = true;
                false
            }
            Some("pre_destroy") => {
                is_pre = true;
                false
            }
            Some("bean") => {
                bean_args = Some(match &a.meta {
                    syn::Meta::List(l) => l.tokens.clone(),
                    _ => TokenStream::new(),
                });
                false
            }
            _ => true,
        });
        if listener_order.is_some() {
            f.attrs.retain(|a| match attr_name(a).as_deref() {
                Some("order") => {
                    match a.parse_args::<syn::Expr>() {
                        Ok(e) => method_order = Some(e),
                        Err(e) => errs.push(e),
                    }
                    false
                }
                _ => true,
            });
            if let Some(e) = errs.pop() {
                return Err(e);
            }
            listeners.push(listener_method(&cx, &self_ty, f, method_order.take())?);
        }
        let m = &f.sig.ident;
        if is_post || is_pre {
            let has_self = matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_)));
            if !has_self || f.sig.inputs.len() != 1 {
                return Err(syn::Error::new(
                    f.sig.span(),
                    "#[post_construct]/#[pre_destroy] methods take only `&self`",
                ));
            }
            let cb = if f.sig.asyncness.is_some() {
                quote! {
                    #cx::__private::Callback::async_fn::<#self_ty, _>(|__t| async move {
                        #cx::__private::IntoCallbackResult::into_callback_result(__t.#m().await)
                    })
                }
            } else {
                quote! {
                    #cx::__private::Callback::sync::<#self_ty>(|__t| {
                        #cx::__private::IntoCallbackResult::into_callback_result(__t.#m())
                    })
                }
            };
            if is_post {
                post.push(cb);
            } else {
                pre.push(cb);
            }
        }
        if let Some(args) = bean_args {
            if stereotype != "configuration" {
                return Err(syn::Error::new(
                    f.sig.span(),
                    "#[bean] methods must be inside a `#[configuration] impl` block",
                ));
            }
            beans.push(bean_method(&cx, &self_ty, f, args)?);
        }
    }
    let bean_impl = if beans.is_empty() {
        quote!()
    } else {
        quote! {
            impl #cx::__private::BeanMethods for #self_ty {
                fn bean_method_definitions() -> ::std::vec::Vec<#cx::BeanDefinition> {
                    ::std::vec![#(#beans),*]
                }
            }
        }
    };
    let lifecycle_impl = if post.is_empty() && pre.is_empty() {
        quote!()
    } else {
        quote! {
            impl #cx::__private::LifecycleMethods for #self_ty {
                fn post_construct_callbacks() -> ::std::vec::Vec<#cx::__private::Callback> {
                    ::std::vec![#(#post),*]
                }
                fn pre_destroy_callbacks() -> ::std::vec::Vec<#cx::__private::Callback> {
                    ::std::vec![#(#pre),*]
                }
            }
        }
    };
    let listener_impl = if listeners.is_empty() {
        quote!()
    } else {
        quote! {
            impl #cx::__private::EventListenerMethodsProvider for #self_ty {
                fn event_listener_methods() -> ::std::vec::Vec<#cx::ListenerMethod> {
                    ::std::vec![#(#listeners),*]
                }
            }
        }
    };
    Ok(quote! {
        #imp
        #bean_impl
        #lifecycle_impl
        #listener_impl
    })
}

/// One `#[event_listener]` method: `fn on(&self, e: &E)` or `async fn on(&self, e: &E)`,
/// returning `()` or `Result<(), E>`. Spring: `@EventListener` (+ `@Order` on the method).
fn listener_method(
    cx: &TokenStream,
    self_ty: &Type,
    f: &syn::ImplItemFn,
    order: Option<syn::Expr>,
) -> syn::Result<TokenStream> {
    let m = &f.sig.ident;
    let name = m.to_string();
    let has_self = matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_)));
    let ev = match (has_self, f.sig.inputs.len(), f.sig.inputs.iter().nth(1)) {
        (true, 2, Some(FnArg::Typed(pt))) => match &*pt.ty {
            Type::Reference(r) if r.mutability.is_none() => (*r.elem).clone(),
            _ => {
                return Err(syn::Error::new(
                    pt.ty.span(),
                    "#[event_listener] takes the event by shared reference: `fn on(&self, event: &MyEvent)`",
                ));
            }
        },
        _ => {
            return Err(syn::Error::new(
                f.sig.span(),
                "#[event_listener] methods take `&self` and the event: `fn on(&self, event: &MyEvent)`",
            ));
        }
    };
    let order = match order {
        Some(e) => quote!(::core::option::Option::Some(#e)),
        None => quote!(::core::option::Option::None),
    };
    Ok(if f.sig.asyncness.is_some() {
        quote! {
            #cx::ListenerMethod::async_fn::<#self_ty, #ev>(#name, #order, |__t, __e| {
                ::std::boxed::Box::pin(async move {
                    #cx::__private::IntoCallbackResult::into_callback_result(__t.#m(__e).await)
                })
            })
        }
    } else {
        quote! {
            #cx::ListenerMethod::sync::<#self_ty, #ev>(#name, #order, |__t, __e| {
                #cx::__private::IntoCallbackResult::into_callback_result(__t.#m(__e))
            })
        }
    })
}

/// One `#[bean]` method -> a `BeanDefinition` expression.
fn bean_method(
    cx: &TokenStream,
    self_ty: &Type,
    f: &mut syn::ImplItemFn,
    args: TokenStream,
) -> syn::Result<TokenStream> {
    let mut opts = BeanOpts::new();
    opts.parse_args(args)?;
    opts.take_helpers(&mut f.attrs)?;
    let m = &f.sig.ident;
    let name = opts.name.clone().unwrap_or_else(|| camel(&m.to_string()));
    let ReturnType::Type(_, ret) = &f.sig.output else {
        return Err(syn::Error::new(
            f.sig.span(),
            "#[bean] methods must return the bean",
        ));
    };
    let (bean_ty, wrap) = bean_return(ret)?;
    let has_self = matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_)));
    let mut resolve = Vec::new();
    let mut call_args = Vec::new();
    let mut deps = Vec::new();
    for (i, a) in f.sig.inputs.iter_mut().enumerate() {
        let FnArg::Typed(pt) = a else { continue };
        let po = take_point_opts(&mut pt.attrs)?;
        let ty = &pt.ty;
        let pname = match &*pt.pat {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            _ => None,
        };
        if let Some(expr) = &po.value {
            let v = format_ident!("__a{}", i);
            let r = value_resolution(cx, ty, expr);
            resolve.push(quote!(let #v: #ty = #r;));
            call_args.push(quote!(#v));
            continue;
        }
        if classify(ty).is_none() {
            return Err(syn::Error::new(
                ty.span(),
                "#[bean] parameters must be Arc<T>, Option<Arc<T>>, Vec<Arc<T>>, ObjectProvider<T> or a #[value(\"${..}\")] value",
            ));
        }
        let q = match &po.qualifier {
            Some(q) => quote!(::core::option::Option::Some(#q)),
            None => quote!(::core::option::Option::None),
        };
        let n = match &pname {
            Some(n) => quote!(::core::option::Option::Some(#n)),
            None => quote!(::core::option::Option::None),
        };
        let v = format_ident!("__a{}", i);
        resolve.push(quote_spanned!(ty.span()=> let #v: #ty = <#ty as #cx::__private::Injectable>::resolve(__bf, #q, #n)?;));
        deps.push(quote!(.dependency(<#ty as #cx::__private::Injectable>::dependency(#q, #n))));
        call_args.push(quote!(#v));
    }
    let call = if has_self {
        quote!(__bf.get_bean::<#self_ty>()?.#m(#(#call_args),*))
    } else {
        quote!(<#self_ty>::#m(#(#call_args),*))
    };
    let self_dep = if has_self {
        quote!(.dependency(#cx::__private::Dependency::of::<#self_ty>(#cx::beans::DependencyKind::Required)))
    } else {
        quote!()
    };
    let wrapped = match wrap {
        Wrap::Arc => quote!(#call),
        Wrap::Owned => quote!(#cx::__private::Owned(#call)),
        Wrap::Result => quote!(#call),
        Wrap::OwnedResult => quote!(#cx::__private::OwnedResult(#call)),
    };
    let calls = opts.builder_calls();
    let ext_calls = opts.extension_calls(cx);
    let span = f.sig.ident.span();
    Ok(quote_spanned! {span=>
        {
            #[allow(unused_imports)]
            use #cx::__private::{
                OrderFallback as _, OrderedSpecific as _, PriorityOrderedSpecific as _,
                InitFallback as _, InitSpecific as _, DestroyFallback as _, DestroySpecific as _,
            };
            let __probe = #cx::__private::Probe::<#bean_ty>::new();
            let mut __b = #cx::BeanDefinition::builder::<#bean_ty>(#name)
                .factory(|__bf: &#cx::DefaultListableBeanFactory| {
                    #(#resolve)*
                    #cx::__private::BeanReturn::<#bean_ty>::into_bean(#wrapped)
                })
                .stereotype("bean")
                #self_dep
                #(#deps)*
                #calls
                #ext_calls
                .source(::core::concat!(::core::module_path!(), "::", ::core::stringify!(#m)));
            if let ::core::option::Option::Some(__c) = (&__probe).init_callback() {
                __b = __b.init(__c);
            }
            if let ::core::option::Option::Some(__c) = (&__probe).destroy_callback() {
                __b = __b.destroy(__c);
            }
            if let ::core::option::Option::Some(__f) = (&&&__probe).order_fn() {
                __b = __b.extension(#cx::__private::InstanceOrder::new::<#bean_ty>(__f));
            }
            __b.build()
        }
    })
}

enum Wrap {
    Arc,
    Owned,
    Result,
    OwnedResult,
}

/// `T` / `Arc<T>` / `Result<T, E>` / `Result<Arc<T>, E>` -> (bean type, wrapping).
fn bean_return(ret: &Type) -> syn::Result<(Type, Wrap)> {
    if let Type::Path(p) = ret {
        if let Some(seg) = p.path.segments.last() {
            if seg.ident == "Result" {
                if let syn::PathArguments::AngleBracketed(a) = &seg.arguments {
                    if let Some(syn::GenericArgument::Type(ok)) = a.args.first() {
                        return Ok(match arc_inner(ok) {
                            Some(inner) => (inner.clone(), Wrap::Result),
                            None => (ok.clone(), Wrap::OwnedResult),
                        });
                    }
                }
                return Err(syn::Error::new(
                    ret.span(),
                    "cannot read the Ok type of this Result",
                ));
            }
        }
    }
    Ok(match arc_inner(ret) {
        Some(inner) => (inner.clone(), Wrap::Arc),
        None => (ret.clone(), Wrap::Owned),
    })
}

/// `#[configuration_properties(prefix = "app")]` on a struct.
pub fn configuration_properties(args: TokenStream, item: TokenStream) -> TokenStream {
    let r = (|| -> syn::Result<TokenStream> {
        let mut s: ItemStruct = syn::parse2(item)?;
        let cx = context_path();
        let mut prefix = String::new();
        let mut name: Option<String> = None;
        let parser = syn::meta::parser(|meta| {
            let key = meta
                .path
                .get_ident()
                .map(|i| i.to_string())
                .unwrap_or_default();
            match key.as_str() {
                "prefix" | "value" => prefix = meta.value()?.parse::<syn::LitStr>()?.value(),
                "name" => name = Some(meta.value()?.parse::<syn::LitStr>()?.value()),
                _ => return Err(meta.error("unknown argument; expected `prefix` or `name`")),
            }
            Ok(())
        });
        syn::parse::Parser::parse2(parser, args)?;
        if !s.generics.params.is_empty() {
            return Err(syn::Error::new(
                s.generics.span(),
                "#[configuration_properties] structs cannot be generic",
            ));
        }
        let mut opts = BeanOpts::new();
        opts.take_helpers(&mut s.attrs)?;
        let ident = &s.ident;
        let bean = name.unwrap_or_else(|| default_bean_name(&ident.to_string()));
        let derives_de = s.attrs.iter().any(|a| {
            a.path().is_ident("derive")
                && a.meta
                    .require_list()
                    .is_ok_and(|l| l.tokens.to_string().contains("Deserialize"))
        });
        let derive = if derives_de {
            quote!()
        } else {
            let serde_path = quote!(#cx::__private::serde).to_string().replace(' ', "");
            quote! {
                #[derive(#cx::__private::serde::Deserialize)]
                #[serde(crate = #serde_path)]
            }
        };
        let calls = opts.builder_calls();
        let ext_calls = opts.extension_calls(&cx);
        Ok(quote! {
            #derive
            #s

            const _: () = {
                impl #cx::Component for #ident {
                    fn definitions() -> ::std::vec::Vec<#cx::BeanDefinition> {
                        ::std::vec![#cx::BeanDefinition::builder::<#ident>(#bean)
                            .factory(|__bf: &#cx::DefaultListableBeanFactory| {
                                #cx::__private::bind_properties::<#ident>(__bf, #prefix)
                            })
                            .stereotype("configuration_properties")
                            .attribute("configuration_properties.prefix", #prefix)
                            #calls
                            #ext_calls
                            .source(::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ident)))
                            .build()]
                    }
                }

                #cx::__private::inventory::submit! {
                    #cx::ComponentRegistration {
                        type_path: ::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ident)),
                        module: ::core::module_path!(),
                        define: <#ident as #cx::Component>::definitions,
                    }
                }
            };
        })
    })();
    r.unwrap_or_else(|e| e.to_compile_error())
}
