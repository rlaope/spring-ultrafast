use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Attribute, Error, Field, Ident, Result};

use crate::inner;

pub(crate) enum Relation {
    Many {
        foreign: Ident,
        order: Option<Ident>,
    },
    One {
        foreign: Ident,
    },
}

impl Relation {
    pub(crate) fn parse(attr: &Attribute) -> Result<Self> {
        let many = attr.path().is_ident("one_to_many");
        let mut foreign = None;
        let mut order = None;
        attr.parse_nested_meta(|meta| {
            if meta
                .path
                .is_ident(if many { "mapped_by" } else { "foreign_key" })
                && foreign.is_none()
            {
                foreign = Some(meta.value()?.parse::<Ident>()?);
            } else if many && meta.path.is_ident("order_by") && order.is_none() {
                order = Some(meta.value()?.parse::<Ident>()?);
            } else {
                return Err(meta.error("unexpected or repeated relationship attribute"));
            }
            Ok(())
        })?;
        let foreign = foreign.ok_or_else(|| {
            Error::new_spanned(
                attr,
                "expected mapped_by (one_to_many) or foreign_key (many_to_one)",
            )
        })?;
        Ok(if many {
            Self::Many { foreign, order }
        } else {
            Self::One { foreign }
        })
    }

    pub(crate) fn expand(
        self,
        field: &Field,
        name: &Ident,
        scalar_fields: &[(Ident, bool)],
        rt: &TokenStream,
    ) -> Result<TokenStream> {
        let vis = &field.vis;
        let fetch = format_ident!("fetch_{}", name.to_string().trim_start_matches("r#"));
        match self {
            Self::Many { foreign, order } => {
                let child = inner(&field.ty, "Vec").ok_or_else(|| {
                    Error::new_spanned(&field.ty, "one_to_many requires Vec<Entity>")
                })?;
                let foreign = column_name(&foreign);
                let order = match order {
                    Some(order) => {
                        let order = column_name(&order);
                        quote!(Some(<#child>::#order))
                    }
                    None => quote!(None),
                };
                let batch = format_ident!("{fetch}_for");
                Ok(quote! {
                    #[doc = "Spring JPA @OneToMany: explicitly load the relationship; no SQL is issued by field access."]
                    #vis async fn #fetch(&mut self, repository: &#rt::Repository<#child>) -> Result<(), #rt::jdbc::DataAccessError> {
                        self.#name = match <Self as #rt::MappedEntity>::key(self) {
                            Some(key) => Self::#batch(repository, &[key]).await?,
                            None => Vec::new(),
                        };
                        Ok(())
                    }
                    #[doc = "Spring JPA @OneToMany: load rows for multiple owners with one explicit SQL query."]
                    #vis async fn #batch(repository: &#rt::Repository<#child>, keys: &[<Self as #rt::MappedEntity>::Id]) -> Result<Vec<#child>, #rt::jdbc::DataAccessError> {
                        repository.related(<#child>::#foreign, keys, #order).await
                    }
                })
            }
            Self::One { foreign } => {
                let child = inner(&field.ty, "Option").ok_or_else(|| {
                    Error::new_spanned(&field.ty, "many_to_one requires Option<Entity>")
                })?;
                let optional = scalar_fields
                    .iter()
                    .find_map(|(name, optional)| (name == &foreign).then_some(*optional))
                    .ok_or_else(|| {
                        Error::new_spanned(&foreign, "foreign_key must be a mapped scalar field")
                    })?;
                let key = if optional {
                    quote!(self.#foreign.clone())
                } else {
                    quote!(Some(self.#foreign.clone()))
                };
                Ok(quote! {
                    #[doc = "Spring JPA @ManyToOne: explicitly resolve the optional relationship by its foreign key."]
                    #vis async fn #fetch(&mut self, repository: &#rt::Repository<#child>) -> Result<(), #rt::jdbc::DataAccessError> {
                        let key: Option<<#child as #rt::MappedEntity>::Id> = #key;
                        self.#name = match key {
                            Some(key) => repository.find_by_id(key).await?,
                            None => None,
                        };
                        Ok(())
                    }
                })
            }
        }
    }
}

pub(crate) fn column_name(field: &Ident) -> Ident {
    format_ident!(
        "__orm_column_{}",
        field.to_string().trim_start_matches("r#")
    )
}
