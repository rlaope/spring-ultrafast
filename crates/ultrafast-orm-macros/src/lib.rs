//! Spring-style entity and repository attributes. No runtime reflection.

use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use syn::{Error, Fields, GenericArgument, ItemStruct, LitStr, PathArguments, Result, Type};

mod relation;
mod repository;

use relation::{Relation, column_name};

/// Spring Data `Repository`: generate a `<Trait>Impl` with CRUD and query methods.
/// Derive equality or `starting_with` filters, `and`, and a single `order_by` from
/// Rust field names. `#[query("...")]` uses SQL with named parameters, not JPQL.
#[proc_macro_attribute]
pub fn repository_trait(attr: TokenStream, item: TokenStream) -> TokenStream {
    let target = syn::parse_macro_input!(attr as repository::Target);
    let trait_item = syn::parse_macro_input!(item as syn::ItemTrait);
    repository::expand(target, trait_item)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn runtime() -> Tokens {
    match crate_name("ultrafast-orm") {
        Ok(FoundCrate::Name(name)) => {
            let name = format_ident!("{name}");
            quote!(::#name)
        }
        Ok(FoundCrate::Itself) => quote!(::ultrafast_orm),
        Err(_) => match crate_name("spring-ultrafast")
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
            Ok(FoundCrate::Name(name)) => {
                let name = format_ident!("{name}");
                quote!(::#name::orm)
            }
            _ => quote!(::ultrafast_orm),
        },
    }
}

fn sql_ident(value: &LitStr) -> Result<()> {
    let text = value.value();
    let mut bytes = text.bytes();
    if text.len() <= 63
        && matches!(bytes.next(), Some(b'a'..=b'z' | b'_'))
        && bytes.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    {
        Ok(())
    } else {
        Err(Error::new_spanned(
            value,
            "expected a simple lowercase SQL identifier",
        ))
    }
}

fn inner(ty: &Type, wrapper: &str) -> Option<Type> {
    let Type::Path(path) = ty else { return None };
    let seg = path.path.segments.last()?;
    if seg.ident != wrapper {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &seg.arguments else {
        return None;
    };
    match args.args.first()? {
        GenericArgument::Type(ty) => Some(ty.clone()),
        _ => None,
    }
}

struct Table(LitStr);
impl syn::parse::Parse for Table {
    fn parse(input: syn::parse::ParseStream<'_>) -> Result<Self> {
        input.parse::<syn::Ident>().and_then(|name| {
            if name != "table" {
                return Err(Error::new(name.span(), "expected table = \"name\""));
            }
            input.parse::<syn::Token![=]>()?;
            Ok(Self(input.parse()?))
        })
    }
}

/// Spring/JPA `@Entity` / `@Table`: map a named struct using `#[id]`,
/// `#[generated_value]` on an optional key, and optional `#[column("name")]`.
#[proc_macro_attribute]
pub fn entity(attr: TokenStream, item: TokenStream) -> TokenStream {
    let Table(table) = syn::parse_macro_input!(attr as Table);
    let item = syn::parse_macro_input!(item as ItemStruct);
    expand_entity(table, item)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand_entity(table: LitStr, mut item: ItemStruct) -> Result<Tokens> {
    sql_ident(&table)?;
    let rt = runtime();
    let ident = &item.ident;
    if !item.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &item.generics,
            "mapped entities cannot be generic",
        ));
    }
    let Fields::Named(fields) = &mut item.fields else {
        return Err(Error::new_spanned(
            item,
            "expected a struct with named fields",
        ));
    };
    let mut columns = Vec::new();
    let mut reads = Vec::new();
    let mut values = Vec::new();
    let mut fields_to_columns = Vec::new();
    let mut relations = Vec::new();
    let mut scalar_fields = Vec::new();
    let mut key = None;
    let mut seen = std::collections::HashSet::new();
    for field in &mut fields.named {
        let name = field.ident.as_ref().expect("named fields");
        let mut column = None;
        let mut id = false;
        let mut generated = false;
        let mut relation = None;
        let mut keep = Vec::new();
        for attr in std::mem::take(&mut field.attrs) {
            if attr.path().is_ident("one_to_many") || attr.path().is_ident("many_to_one") {
                if relation.is_some() {
                    return Err(Error::new_spanned(
                        attr,
                        "expected only one relationship attribute",
                    ));
                }
                relation = Some(Relation::parse(&attr)?);
            } else if attr.path().is_ident("column") && column.is_none() {
                column = Some(attr.parse_args::<LitStr>()?);
            } else if attr.path().is_ident("id") && !id && matches!(attr.meta, syn::Meta::Path(_)) {
                id = true;
            } else if attr.path().is_ident("generated_value")
                && !generated
                && matches!(attr.meta, syn::Meta::Path(_))
            {
                generated = true;
            } else if ["column", "id", "generated_value"]
                .iter()
                .any(|n| attr.path().is_ident(n))
            {
                return Err(Error::new_spanned(
                    attr,
                    "invalid or repeated entity mapping attribute",
                ));
            } else {
                keep.push(attr);
            }
        }
        field.attrs = keep;
        if let Some(relation) = relation {
            if id || generated || column.is_some() {
                return Err(Error::new_spanned(
                    name,
                    "relationship fields cannot be mapped as columns or keys",
                ));
            }
            reads.push(quote!(#name: Default::default()));
            relations.push((relation, field.clone(), name.clone()));
            continue;
        }
        scalar_fields.push((name.clone(), inner(&field.ty, "Option").is_some()));
        let col = column
            .unwrap_or_else(|| LitStr::new(name.to_string().trim_start_matches("r#"), name.span()));
        sql_ident(&col)?;
        if !seen.insert(col.value()) {
            return Err(Error::new_spanned(col, "duplicate mapped column"));
        }
        let column_const = column_name(name);
        fields_to_columns.push(quote! {
            #[doc(hidden)]
            #[allow(non_upper_case_globals)]
            pub const #column_const: &'static str = #col;
        });
        if id {
            let optional = inner(&field.ty, "Option");
            if key.is_some() || generated && optional.is_none() {
                return Err(Error::new_spanned(
                    name,
                    "expected one primary key; generated keys must use Option<Id>",
                ));
            }
            key = Some((
                name.clone(),
                col.clone(),
                optional,
                field.ty.clone(),
                generated,
            ));
        } else if generated {
            return Err(Error::new_spanned(name, "generated_value requires #[id]"));
        }
        columns.push(col.clone());
        reads.push(quote!(#name: row.get_by_name(#col)?));
        values.push(quote!(#rt::jdbc::SqlValue::from(self.#name.clone())));
    }
    let Some((key_field, key_column, optional, declared, generated)) = key else {
        return Err(Error::new_spanned(ident, "entity requires one #[id] field"));
    };
    let opt = optional.is_some();
    let key_type = optional.unwrap_or(declared);
    let (get, set) = if opt {
        (
            quote!(self.#key_field.clone()),
            quote!(self.#key_field = Some(id)),
        )
    } else {
        (
            quote!(Some(self.#key_field.clone())),
            quote!(self.#key_field = id),
        )
    };
    let fetches = relations
        .into_iter()
        .map(|(r, field, name)| r.expand(&field, &name, &scalar_fields, &rt))
        .collect::<Result<Vec<_>>>()?;
    Ok(quote! {
        #item
        impl #ident { #(#fields_to_columns)* #(#fetches)* }
        impl #rt::Entity for #ident {
            const MAPPING: #rt::EntityMapping = #rt::EntityMapping {
                table: #table, columns: &[#(#columns),*], id: #key_column, generated: #generated,
            };
            fn from_row(row: &#rt::jdbc::Row<'_>) -> Result<Self, #rt::jdbc::DataAccessError> {
                Ok(Self { #(#reads),* })
            }
            fn values(&self) -> Vec<#rt::jdbc::SqlValue> {
                vec![#(#values),*]
            }
        }
        impl #rt::MappedEntity for #ident {
            type Id = #key_type;
            fn key(&self) -> Option<Self::Id> { #get }
            fn set_id(&mut self, id: Self::Id) { #set; }
        }
    })
}
