use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Error, FnArg, Ident, ItemTrait, LitStr, Pat, Result, Token, TraitItem, Type};

use crate::{inner, runtime};

pub(crate) struct Target(Type);

impl syn::parse::Parse for Target {
    fn parse(input: syn::parse::ParseStream<'_>) -> Result<Self> {
        let name: Ident = input.parse()?;
        if name != "entity" {
            return Err(Error::new(name.span(), "expected entity = Type"));
        }
        input.parse::<Token![=]>()?;
        Ok(Self(input.parse()?))
    }
}

pub(crate) fn expand(Target(entity): Target, mut item: ItemTrait) -> Result<TokenStream> {
    let rt = runtime();
    let name = &item.ident;
    if !item.generics.params.is_empty() || !item.supertraits.is_empty() || item.unsafety.is_some() {
        return Err(Error::new_spanned(
            name,
            "expected a non-generic repository trait without supertraits",
        ));
    }
    let implementation = format_ident!("{name}Impl");
    let vis = &item.vis;
    let mut methods = Vec::new();
    for member in &mut item.items {
        let TraitItem::Fn(method) = member else {
            return Err(Error::new_spanned(
                member,
                "expected an async repository method",
            ));
        };
        let sig = &method.sig;
        let method_name = &sig.ident;
        if sig.asyncness.is_none()
            || method.default.is_some()
            || !sig.generics.params.is_empty()
            || !matches!(sig.receiver(), Some(r) if r.reference.is_some() && r.mutability.is_none() && r.colon_token.is_none())
        {
            return Err(Error::new_spanned(
                sig,
                "expected an async declaration with &self and no generics",
            ));
        }
        if [
            "new",
            "save",
            "find_by_id",
            "find_all",
            "find_all_paged",
            "delete",
            "rows",
        ]
        .iter()
        .any(|n| method_name == n)
        {
            return Err(Error::new_spanned(
                sig,
                "this method is generated automatically",
            ));
        }
        let mut params = Vec::new();
        let mut page = None;
        for arg in sig.inputs.iter().skip(1) {
            let FnArg::Typed(arg) = arg else {
                unreachable!()
            };
            let Pat::Ident(pat) = &*arg.pat else {
                return Err(Error::new_spanned(arg, "expected a named argument"));
            };
            if pat.subpat.is_some() || pat.by_ref.is_some() || pat.mutability.is_some() {
                return Err(Error::new_spanned(pat, "expected a plain argument name"));
            }
            if matches!(&*arg.ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Pageable"))
            {
                if page.replace(&pat.ident).is_some() {
                    return Err(Error::new_spanned(
                        arg,
                        "expected at most one Pageable argument",
                    ));
                }
            } else {
                params.push(&pat.ident);
            }
        }
        let mut named = None;
        let mut keep = Vec::new();
        for attr in std::mem::take(&mut method.attrs) {
            if attr.path().is_ident("query") {
                if named.is_some() {
                    return Err(Error::new_spanned(attr, "duplicate #[query]"));
                }
                named = Some(attr.parse_args::<LitStr>()?);
            } else {
                keep.push(attr);
            }
        }
        method.attrs = keep;
        let syn::ReturnType::Type(_, output) = &sig.output else {
            return Err(Error::new_spanned(
                sig,
                "expected Result<..., DataAccessError>",
            ));
        };
        let value = inner(output, "Result")
            .ok_or_else(|| Error::new_spanned(output, "expected Result<..., DataAccessError>"))?;
        let wrapper = match value {
            Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        };
        let body = if let Some(sql) = named {
            let func = match (page, wrapper.as_deref()) {
                (None, Some("Vec")) => quote!(named_query),
                (None, Some("Option")) => quote!(named_one),
                (None, Some("i64" | "bool")) => quote!(named_value),
                _ => {
                    return Err(Error::new_spanned(
                        output,
                        "named SQL supports Vec<Entity>, Option<Entity>, i64 or bool; use a derived query for paging",
                    ));
                }
            };
            let keys: Vec<_> = params
                .iter()
                .map(|p| p.to_string().trim_start_matches("r#").to_owned())
                .collect();
            quote! {
                let params = #rt::jdbc::MapSqlParameterSource::new() #(.add_value(#keys, #params))*;
                self.rows.#func(#sql, &params).await
            }
        } else {
            let query = parse_query(method_name)?;
            if query.filters.len() != params.len() {
                return Err(Error::new_spanned(
                    sig,
                    "derived filters must have one argument each, in method-name order",
                ));
            }
            let filters = query
                .filters
                .iter()
                .zip(&params)
                .map(|((col, prefix), arg)| {
                    let col = format_ident!("__orm_column_{col}");
                    if *prefix {
                        quote!(#rt::Filter::StartingWith(<#entity>::#col, #arg.to_string()))
                    } else {
                        quote!(#rt::Filter::Equal(<#entity>::#col, #rt::jdbc::SqlValue::from(#arg)))
                    }
                });
            let order = match query.order {
                Some((col, desc)) => {
                    let col = format_ident!("__orm_column_{col}");
                    quote!(Some(#rt::Order(<#entity>::#col, #desc)))
                }
                None => quote!(None),
            };
            let call = match (query.kind, page, wrapper.as_deref()) {
                ("find", Some(p), Some("Page")) => quote!(derived_page(filters, #order, #p)),
                ("find", None, Some("Vec")) => quote!(derived_query(filters, #order)),
                ("find", None, Some("Option")) => quote!(derived_one(filters, #order)),
                ("count", None, Some("i64")) => quote!(derived_count(filters)),
                ("exists", None, Some("bool")) => quote!(derived_exists(filters)),
                _ => {
                    return Err(Error::new_spanned(
                        output,
                        "result does not match this derived query or Pageable argument",
                    ));
                }
            };
            quote! {
                let filters = vec![#(#filters),*];
                self.rows.#call.await
            }
        };
        let attrs = &method.attrs;
        methods.push(quote! { #(#attrs)* #sig { #body } });
    }
    Ok(quote! {
        #[allow(async_fn_in_trait)]
        #item
        #[doc = "Spring Data generated repository implementation; construct it with the application's JdbcTemplate."]
        #vis struct #implementation {
            rows: #rt::Repository<#entity>,
        }
        impl #implementation {
            #[doc = "Constructs the Spring Data repository on a transaction-aware JdbcTemplate."]
            #vis fn new(jdbc: #rt::jdbc::JdbcTemplate) -> Result<Self, #rt::jdbc::DataAccessError> {
                Ok(Self { rows: #rt::Repository::new(jdbc)? })
            }
            #[doc = "Spring Data save: insert a new row or store changes to an existing row."]
            #vis async fn save(&self, entity: &mut #entity) -> Result<(), #rt::jdbc::DataAccessError> {
                self.rows.save(entity).await
            }
            #[doc = "Spring Data findById: returns None when the primary key is absent."]
            #vis async fn find_by_id(&self, id: <#entity as #rt::MappedEntity>::Id) -> Result<Option<#entity>, #rt::jdbc::DataAccessError> {
                self.rows.find_by_id(id).await
            }
            #[doc = "Spring Data findAll: selects all mapped rows."]
            #vis async fn find_all(&self) -> Result<Vec<#entity>, #rt::jdbc::DataAccessError> {
                self.rows.find_all().await
            }
            #[doc = "Spring Data findAll(Pageable): selects an unsorted page of mapped rows."]
            #vis async fn find_all_paged(&self, page: #rt::Pageable) -> Result<#rt::Page<#entity>, #rt::jdbc::DataAccessError> {
                self.rows.find_all_paged(page).await
            }
            #[doc = "Spring Data deleteById: reports whether a row was deleted."]
            #vis async fn delete(&self, id: <#entity as #rt::MappedEntity>::Id) -> Result<bool, #rt::jdbc::DataAccessError> {
                self.rows.delete(id).await
            }
            #[doc = "Returns the typed repository for explicit relation fetch and lower-level SQL operations."]
            #vis fn rows(&self) -> &#rt::Repository<#entity> { &self.rows }
        }
        impl #name for #implementation { #(#methods)* }
    })
}

struct Derived<'a> {
    kind: &'a str,
    filters: Vec<(String, bool)>,
    order: Option<(String, bool)>,
}

fn parse_query(method: &Ident) -> Result<Derived<'static>> {
    let name = method.to_string();
    let fail = || {
        Error::new_spanned(
            method,
            "expected find_by_, count_by_, exists_by_, or order_by_; use #[query] for other names",
        )
    };
    let (kind, filter, order) = if let Some(order) = name
        .strip_prefix("order_by_")
        .or_else(|| name.strip_prefix("find_all_order_by_"))
    {
        ("find", None, Some(order))
    } else {
        let (kind, rest) = ["find", "count", "exists"]
            .into_iter()
            .find_map(|kind| rest_after_prefix(&name, kind).map(|rest| (kind, rest)))
            .ok_or_else(fail)?;
        let (filter, order) = rest
            .split_once("_order_by_")
            .map_or((rest, None), |(f, o)| (f, Some(o)));
        (kind, Some(filter), order)
    };
    let checked = |text: &str| -> Result<String> {
        if text.is_empty()
            || !text
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        {
            Err(fail())
        } else {
            Ok(text.to_owned())
        }
    };
    let mut filters = Vec::new();
    if let Some(filter) = filter {
        for part in filter.split("_and_") {
            let (column, prefix) = part
                .strip_suffix("_starting_with")
                .map_or((part, false), |col| (col, true));
            filters.push((checked(column)?, prefix));
        }
    }
    if order.is_some() && kind != "find" {
        return Err(Error::new_spanned(
            method,
            "count/exists queries cannot request ordering",
        ));
    }
    let order = order
        .map(|part| {
            let (col, desc) = if let Some(col) = part.strip_suffix("_desc") {
                (col, true)
            } else {
                (part.strip_suffix("_asc").unwrap_or(part), false)
            };
            Ok::<_, Error>((checked(col)?, desc))
        })
        .transpose()?;
    Ok(Derived {
        kind,
        filters,
        order,
    })
}

fn rest_after_prefix<'a>(name: &'a str, kind: &str) -> Option<&'a str> {
    name.strip_prefix(kind)?.strip_prefix("_by_")
}
