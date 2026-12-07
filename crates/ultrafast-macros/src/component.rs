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
    for it in imp.items.iter_mut() {
        let ImplItem::Fn(f) = it else { continue };
        let mut is_post = false;
        let mut is_pre = false;
        let mut bean_args: Option<TokenStream> = None;
        f.attrs.retain(|a| match attr_name(a).as_deref() {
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
    Ok(quote! {
        #imp
        #bean_impl
        #lifecycle_impl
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
        if classify(ty).is_none() {
            return Err(syn::Error::new(
                ty.span(),
                "#[bean] parameters must be Arc<T>, Option<Arc<T>>, Vec<Arc<T>> or ObjectProvider<T>",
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
