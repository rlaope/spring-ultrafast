//! Spring Data PetClinic repositories on `ultrafast::orm`. Mapped database rows are
//! kept separate from controller models. Aggregate loading and writes stay explicit:
//! fetch the required relations in batches and only update changed owner/pet rows.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;
use ultrafast::jdbc::{DataAccessError, JdbcTemplate, Row};
use ultrafast::orm::{Page, Pageable, Repository, entity, repository_trait};
use ultrafast::repository;
use ultrafast::tx::transactional;

use crate::model::{Owner, Page as ClinicPage, Pet, PetType, Specialty, Vet, Visit};

pub use ultrafast::orm::escape_like;

#[entity(table = "owners")]
struct OwnerRow {
    #[id]
    #[generated_value]
    id: Option<i32>,
    first_name: Option<String>,
    last_name: Option<String>,
    address: Option<String>,
    city: Option<String>,
    telephone: Option<String>,
    #[one_to_many(mapped_by = owner_id, order_by = name)]
    pets: Vec<PetRow>,
}

#[entity(table = "pets")]
struct PetRow {
    #[id]
    #[generated_value]
    id: Option<i32>,
    name: Option<String>,
    birth_date: Option<NaiveDate>,
    type_id: Option<i32>,
    owner_id: Option<i32>,
    #[many_to_one(foreign_key = type_id)]
    pet_type: Option<PetTypeRow>,
    #[one_to_many(mapped_by = pet_id, order_by = date)]
    visits: Vec<VisitRow>,
}

#[entity(table = "visits")]
struct VisitRow {
    #[id]
    #[generated_value]
    id: Option<i32>,
    pet_id: Option<i32>,
    #[column("visit_date")]
    date: Option<NaiveDate>,
    description: Option<String>,
}

#[entity(table = "types")]
#[derive(Clone)]
struct PetTypeRow {
    #[id]
    id: i32,
    name: Option<String>,
}

#[entity(table = "vets")]
struct VetRow {
    #[id]
    id: i32,
    first_name: Option<String>,
    last_name: Option<String>,
}

#[repository_trait(entity = OwnerRow)]
trait OwnerRows {
    async fn find_by_last_name_starting_with(
        &self,
        last_name: &str,
        pageable: Pageable,
    ) -> Result<Page<OwnerRow>, DataAccessError>;
}

#[repository_trait(entity = PetTypeRow)]
trait PetTypeRows {
    #[query("SELECT id, name FROM types ORDER BY name")]
    async fn find_pet_types(&self) -> Result<Vec<PetTypeRow>, DataAccessError>;
}

impl From<OwnerRow> for Owner {
    fn from(row: OwnerRow) -> Self {
        Self {
            id: row.id,
            first_name: row.first_name,
            last_name: row.last_name,
            address: row.address,
            city: row.city,
            telephone: row.telephone,
            pets: row.pets.into_iter().map(Pet::from).collect(),
        }
    }
}

impl From<PetRow> for Pet {
    fn from(row: PetRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            birth_date: row.birth_date,
            pet_type: row.pet_type.map(PetType::from),
            visits: row.visits.into_iter().map(Visit::from).collect(),
        }
    }
}

impl From<VisitRow> for Visit {
    fn from(row: VisitRow) -> Self {
        Self {
            id: row.id,
            date: row.date,
            description: row.description,
        }
    }
}

impl From<PetTypeRow> for PetType {
    fn from(row: PetTypeRow) -> Self {
        Self {
            id: row.id,
            name: row.name.unwrap_or_default(),
        }
    }
}

fn into_page<T, U>(page: Page<T>, content: Vec<U>) -> ClinicPage<U> {
    ClinicPage {
        content,
        total_elements: page.total_elements,
        size: page.pageable.size(),
    }
}

/// Spring PetClinic: `OwnerRepository extends JpaRepository<Owner, Integer>`.
#[repository]
pub struct OwnerRepository {
    jdbc: Arc<JdbcTemplate>,
}

impl OwnerRepository {
    async fn load_pets(
        &self,
        owners: &mut [OwnerRow],
        with_visits: bool,
    ) -> Result<(), DataAccessError> {
        let ids: Vec<_> = owners.iter().filter_map(|o| o.id).collect();
        let pets = Repository::new((*self.jdbc).clone())?;
        let mut rows = OwnerRow::fetch_pets_for(&pets, &ids).await?;
        let type_ids: Vec<_> = rows.iter().filter_map(|p| p.type_id).collect();
        let types: HashMap<_, _> = Repository::<PetTypeRow>::new((*self.jdbc).clone())?
            .find_ids(&type_ids)
            .await?
            .into_iter()
            .map(|t| (t.id, t))
            .collect();
        if with_visits {
            let ids: Vec<_> = rows.iter().filter_map(|p| p.id).collect();
            let visits = Repository::new((*self.jdbc).clone())?;
            let mut by_pet: HashMap<_, Vec<_>> = HashMap::new();
            for visit in PetRow::fetch_visits_for(&visits, &ids).await? {
                by_pet.entry(visit.pet_id).or_default().push(visit);
            }
            for pet in &mut rows {
                pet.visits = by_pet.remove(&pet.id).unwrap_or_default();
            }
        }
        let mut by_owner: HashMap<_, Vec<_>> = HashMap::new();
        for mut row in rows {
            row.pet_type = row.type_id.and_then(|id| types.get(&id).cloned());
            by_owner.entry(row.owner_id).or_default().push(row);
        }
        for owner in owners {
            owner.pets = by_owner.remove(&owner.id).unwrap_or_default();
        }
        Ok(())
    }

    /// Spring: `Page<Owner> findByLastNameStartingWith(String, Pageable)`.
    #[transactional(read_only)]
    pub async fn find_by_last_name_starting_with(
        &self,
        last_name: &str,
        page_index: i64,
        size: i64,
    ) -> Result<ClinicPage<Owner>, DataAccessError> {
        let repo = OwnerRowsImpl::new((*self.jdbc).clone())?;
        let mut page = repo
            .find_by_last_name_starting_with(last_name, Pageable::new(page_index, size)?)
            .await?;
        self.load_pets(&mut page.content, false).await?;
        let content = std::mem::take(&mut page.content)
            .into_iter()
            .map(Owner::from)
            .collect();
        Ok(into_page(page, content))
    }

    /// Spring: `Optional<Owner> findById(Integer id)`, with pets and ordered visits.
    #[transactional(read_only)]
    pub async fn find_by_id(&self, id: i32) -> Result<Option<Owner>, DataAccessError> {
        let repo = OwnerRowsImpl::new((*self.jdbc).clone())?;
        let Some(mut row) = repo.find_by_id(id).await? else {
            return Ok(None);
        };
        self.load_pets(std::slice::from_mut(&mut row), true).await?;
        Ok(Some(row.into()))
    }

    /// Spring: `save(owner)` including pets and visits. Cascading changes are explicit.
    #[transactional]
    pub async fn save(&self, owner: &mut Owner) -> Result<(), DataAccessError> {
        let owners = OwnerRowsImpl::new((*self.jdbc).clone())?;
        let pets = Repository::<PetRow>::new((*self.jdbc).clone())?;
        let visits = Repository::<VisitRow>::new((*self.jdbc).clone())?;
        let mut row = OwnerRow {
            id: owner.id,
            first_name: owner.first_name.clone(),
            last_name: owner.last_name.clone(),
            address: owner.address.clone(),
            city: owner.city.clone(),
            telephone: owner.telephone.clone(),
            pets: Vec::new(),
        };
        let id = if let Some(id) = owner.id {
            let current = owners.find_by_id(id).await?;
            if current.is_none_or(|c| {
                (
                    &c.first_name,
                    &c.last_name,
                    &c.address,
                    &c.city,
                    &c.telephone,
                ) != (
                    &row.first_name,
                    &row.last_name,
                    &row.address,
                    &row.city,
                    &row.telephone,
                )
            }) {
                owners.rows().update(&row).await?;
            }
            id
        } else {
            owners.save(&mut row).await?;
            owner.id = row.id;
            row.id
                .ok_or_else(|| DataAccessError::EmptyResult { expected: 1 })?
        };
        let current_pets = OwnerRow::fetch_pets_for(&pets, &[id]).await?;
        for pet in &mut owner.pets {
            let mut row = PetRow {
                id: pet.id,
                name: pet.name.clone(),
                birth_date: pet.birth_date,
                type_id: pet.pet_type.as_ref().map(|t| t.id),
                owner_id: Some(id),
                pet_type: None,
                visits: Vec::new(),
            };
            let pet_id = if let Some(pet_id) = pet.id {
                if current_pets
                    .iter()
                    .find(|c| c.id == Some(pet_id))
                    .is_none_or(|c| {
                        (&c.name, c.birth_date, c.type_id)
                            != (&row.name, row.birth_date, row.type_id)
                    })
                {
                    pets.update(&row).await?;
                }
                pet_id
            } else {
                pets.save(&mut row).await?;
                pet.id = row.id;
                row.id
                    .ok_or_else(|| DataAccessError::EmptyResult { expected: 1 })?
            };
            for visit in pet.visits.iter_mut().filter(|v| v.id.is_none()) {
                let mut row = VisitRow {
                    id: None,
                    pet_id: Some(pet_id),
                    date: visit.date,
                    description: visit.description.clone(),
                };
                visits.save(&mut row).await?;
                visit.id = row.id;
            }
        }
        Ok(())
    }
}

/// Spring PetClinic: `PetTypeRepository`.
#[repository]
pub struct PetTypeRepository {
    jdbc: Arc<JdbcTemplate>,
}

impl PetTypeRepository {
    /// Spring: `List<PetType> findPetTypes()`.
    #[transactional(read_only)]
    pub async fn find_pet_types(&self) -> Result<Vec<PetType>, DataAccessError> {
        let repo = PetTypeRowsImpl::new((*self.jdbc).clone())?;
        Ok(repo
            .find_pet_types()
            .await?
            .into_iter()
            .map(PetType::from)
            .collect())
    }
}

/// Spring PetClinic: `VetRepository extends Repository<Vet, Integer>`.
#[repository]
pub struct VetRepository {
    jdbc: Arc<JdbcTemplate>,
}

impl VetRepository {
    async fn with_specialties(&self, rows: Vec<VetRow>) -> Result<Vec<Vet>, DataAccessError> {
        let mut by_vet: HashMap<i32, Vec<Specialty>> = HashMap::new();
        if !rows.is_empty() {
            // The join table has no single primary key; this is an explicit projection.
            let specialties = self.jdbc.query(
                "SELECT vs.vet_id, s.id, s.name FROM vet_specialties vs JOIN specialties s ON s.id = vs.specialty_id",
                &|r: &Row<'_>, _n: usize| Ok((r.get::<i32>(0)?, Specialty {
                    id: r.get(1)?, name: r.get::<Option<String>>(2)?.unwrap_or_default(), is_new: false,
                })),
                &[],
            ).await?;
            for (vet_id, specialty) in specialties {
                by_vet.entry(vet_id).or_default().push(specialty);
            }
        }
        Ok(rows
            .into_iter()
            .map(|row| {
                let mut specialties = by_vet.remove(&row.id).unwrap_or_default();
                specialties.sort_by(|a, b| a.name.cmp(&b.name));
                Vet {
                    first_name: row.first_name.unwrap_or_default(),
                    id: row.id,
                    last_name: row.last_name.unwrap_or_default(),
                    is_new: false,
                    nr_of_specialties: specialties.len(),
                    specialties,
                }
            })
            .collect())
    }

    /// Spring: `Collection<Vet> findAll()`.
    #[transactional(read_only)]
    pub async fn find_all(&self) -> Result<Vec<Vet>, DataAccessError> {
        self.with_specialties(Repository::new((*self.jdbc).clone())?.find_all().await?)
            .await
    }

    /// Spring: `Page<Vet> findAll(Pageable pageable)`.
    #[transactional(read_only)]
    pub async fn find_all_paged(
        &self,
        page_index: i64,
        size: i64,
    ) -> Result<ClinicPage<Vet>, DataAccessError> {
        let repo = Repository::new((*self.jdbc).clone())?;
        let mut page = repo
            .find_all_paged(Pageable::new(page_index, size)?)
            .await?;
        let content = self
            .with_specialties(std::mem::take(&mut page.content))
            .await?;
        Ok(into_page(page, content))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_values_are_escaped_like_spring_data() {
        assert_eq!(escape_like("Da_v%is\\"), "Da\\_v\\%is\\\\");
        assert_eq!(escape_like(""), "");
    }

    #[tokio::test]
    async fn page_totals_follow_pageable_execution_utils() {
        let never = || async { Err::<i64, _>(DataAccessError::EmptyResult { expected: 1 }) };
        let p = Page::from_content(vec![1, 2], Pageable::new(0, 5).unwrap(), never())
            .await
            .expect("page");
        assert_eq!(p.total_elements, 2);
        let p = Page::from_content(vec![1], Pageable::new(1, 5).unwrap(), never())
            .await
            .expect("page");
        assert_eq!(p.total_elements, 6);
        let p = Page::from_content(vec![1, 2, 3, 4, 5], Pageable::new(0, 5).unwrap(), async {
            Ok(10)
        })
        .await
        .expect("page");
        assert_eq!(p.total_pages(), 2);
    }
}
