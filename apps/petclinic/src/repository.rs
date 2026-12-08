//! Repositories. Spring PetClinic: `OwnerRepository`, `PetTypeRepository` and
//! `VetRepository` (Spring Data JPA interfaces). They are written here with `JdbcTemplate`
//! and keep the same queries, ordering and paging semantics:
//!
//! - `findByLastNameStartingWith(lastName, pageable)`: `last_name LIKE ? ESCAPE '\'` with the
//!   value escaped like Spring Data's `EscapeCharacter.DEFAULT`, no sort, and
//!   `PageableExecutionUtils#getPage` for the total (the count query runs only when needed).
//! - `@OrderBy("name")` on `Owner.pets` and `@OrderBy("date ASC")` on `Pet.visits`.
//! - `save` behaves like `merge` + flush with Hibernate's dirty checking: an `UPDATE` is
//!   issued only for rows whose values changed, new pets and visits are inserted.
//! - `@Transactional(readOnly = true)` reads and `@Transactional` writes (Spring Data's
//!   `SimpleJpaRepository#save`).

use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;
use ultrafast::jdbc::{
    DataAccessError, JdbcTemplate, MapSqlParameterSource, NamedParameterJdbcTemplate, Row, args,
};
use ultrafast::repository;
use ultrafast::tx::transactional;

use crate::model::{Owner, Page, Pet, PetType, Specialty, Vet, Visit};

/// Spring Data: `EscapeCharacter.DEFAULT.escape(value)` for `LIKE` patterns.
pub fn escape_like(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Spring Data: `PageableExecutionUtils#getPage`: the total is derived from the content when
/// possible, otherwise `count` runs.
async fn page_of<T, F>(
    content: Vec<T>,
    page_index: i64,
    size: i64,
    count: F,
) -> Result<Page<T>, DataAccessError>
where
    F: std::future::Future<Output = Result<i64, DataAccessError>>,
{
    let offset = page_index * size;
    let len = content.len() as i64;
    let total = if offset == 0 {
        if size > len { len } else { count.await? }
    } else if len != 0 && size > len {
        offset + len
    } else {
        count.await?
    };
    Ok(Page {
        content,
        total_elements: total,
        size,
    })
}

fn owner_row(r: &Row<'_>) -> Result<Owner, DataAccessError> {
    Ok(Owner {
        id: Some(r.get::<i32>(0)?),
        first_name: r.get(1)?,
        last_name: r.get(2)?,
        address: r.get(3)?,
        city: r.get(4)?,
        telephone: r.get(5)?,
        pets: Vec::new(),
    })
}

/// A pet row with its owner id (`id, name, birth_date, type_id, type_name, owner_id`).
fn pet_row(r: &Row<'_>) -> Result<(Option<i32>, Pet), DataAccessError> {
    let type_id: Option<i32> = r.get(3)?;
    let type_name: Option<String> = r.get(4)?;
    Ok((
        r.get(5)?,
        Pet {
            id: Some(r.get::<i32>(0)?),
            name: r.get(1)?,
            birth_date: r.get::<Option<NaiveDate>>(2)?,
            pet_type: type_id.map(|id| PetType {
                id,
                name: type_name.unwrap_or_default(),
            }),
            visits: Vec::new(),
        },
    ))
}

const OWNER_COLUMNS: &str = "id, first_name, last_name, address, city, telephone";

const PET_SELECT: &str = "SELECT p.id, p.name, p.birth_date, t.id, t.name, p.owner_id \
     FROM pets p LEFT JOIN types t ON t.id = p.type_id";

/// Spring PetClinic: `OwnerRepository extends JpaRepository<Owner, Integer>`.
#[repository]
pub struct OwnerRepository {
    jdbc: Arc<JdbcTemplate>,
}

impl OwnerRepository {
    fn named(&self) -> NamedParameterJdbcTemplate {
        NamedParameterJdbcTemplate::from_jdbc_template((*self.jdbc).clone())
    }

    /// Loads the pets (`@OrderBy("name")`) of the given owners, grouped by owner id.
    async fn pets_of(&self, owner_ids: &[i32]) -> Result<HashMap<i32, Vec<Pet>>, DataAccessError> {
        let mut out: HashMap<i32, Vec<Pet>> = HashMap::new();
        if owner_ids.is_empty() {
            return Ok(out);
        }
        let params = MapSqlParameterSource::new().add_list("ids", owner_ids.iter().copied());
        let rows = self
            .named()
            .query(
                &format!("{PET_SELECT} WHERE p.owner_id IN (:ids) ORDER BY p.name"),
                &params,
                &|r: &Row<'_>, _n: usize| pet_row(r),
            )
            .await?;
        for (owner_id, pet) in rows {
            if let Some(o) = owner_id {
                out.entry(o).or_default().push(pet);
            }
        }
        Ok(out)
    }

    /// Spring: `Page<Owner> findByLastNameStartingWith(String lastName, Pageable pageable)`.
    /// `page_index` is zero based (`PageRequest.of(page - 1, size)`).
    #[transactional(read_only)]
    pub async fn find_by_last_name_starting_with(
        &self,
        last_name: &str,
        page_index: i64,
        size: i64,
    ) -> Result<Page<Owner>, DataAccessError> {
        let pattern = format!("{}%", escape_like(last_name));
        let mut owners = self
            .jdbc
            .query(
                &format!(
                    "SELECT {OWNER_COLUMNS} FROM owners WHERE last_name LIKE ? ESCAPE '\\' \
                     LIMIT ? OFFSET ?"
                ),
                &|r: &Row<'_>, _n: usize| owner_row(r),
                &args![pattern.clone(), size, page_index * size],
            )
            .await?;
        let ids: Vec<i32> = owners.iter().filter_map(|o| o.id).collect();
        let mut pets = self.pets_of(&ids).await?;
        for o in &mut owners {
            if let Some(p) = o.id.and_then(|id| pets.remove(&id)) {
                o.pets = p;
            }
        }
        let jdbc = self.jdbc.clone();
        page_of(owners, page_index, size, async move {
            jdbc.query_for_i64(
                "SELECT count(*) FROM owners WHERE last_name LIKE ? ESCAPE '\\'",
                &args![pattern],
            )
            .await
        })
        .await
    }

    /// Spring: `Optional<Owner> findById(Integer id)`, with the eager pets (ordered by name)
    /// and their visits (ordered by date).
    #[transactional(read_only)]
    pub async fn find_by_id(&self, id: i32) -> Result<Option<Owner>, DataAccessError> {
        let mut found = self
            .jdbc
            .query(
                &format!("SELECT {OWNER_COLUMNS} FROM owners WHERE id = ?"),
                &|r: &Row<'_>, _n: usize| owner_row(r),
                &args![id],
            )
            .await?;
        let Some(mut owner) = found.pop() else {
            return Ok(None);
        };
        owner.pets = self.pets_of(&[id]).await?.remove(&id).unwrap_or_default();
        let pet_ids: Vec<i32> = owner.pets.iter().filter_map(|p| p.id).collect();
        if !pet_ids.is_empty() {
            let params = MapSqlParameterSource::new().add_list("ids", pet_ids);
            let visits = self
                .named()
                .query(
                    "SELECT id, pet_id, visit_date, description FROM visits \
                     WHERE pet_id IN (:ids) ORDER BY visit_date",
                    &params,
                    &|r: &Row<'_>, _n: usize| {
                        Ok((
                            r.get::<Option<i32>>(1)?,
                            Visit {
                                id: Some(r.get::<i32>(0)?),
                                date: r.get(2)?,
                                description: r.get(3)?,
                            },
                        ))
                    },
                )
                .await?;
            for (pet_id, visit) in visits {
                if let Some(p) = owner.pets.iter_mut().find(|p| p.id == pet_id) {
                    p.visits.push(visit);
                }
            }
        }
        Ok(Some(owner))
    }

    /// Spring: `save(owner)` / `saveAndFlush(owner)` with `CascadeType.ALL` to pets and visits.
    /// Assigns generated ids to new rows.
    #[transactional]
    pub async fn save(&self, owner: &mut Owner) -> Result<(), DataAccessError> {
        let id = match owner.id {
            None => {
                let id: i32 = self
                    .jdbc
                    .query_for_value(
                        "INSERT INTO owners (first_name, last_name, address, city, telephone) \
                         VALUES (?, ?, ?, ?, ?) RETURNING id",
                        &args![
                            owner.first_name.clone(),
                            owner.last_name.clone(),
                            owner.address.clone(),
                            owner.city.clone(),
                            owner.telephone.clone()
                        ],
                    )
                    .await?;
                owner.id = Some(id);
                id
            }
            Some(id) => {
                let current = self
                    .jdbc
                    .query(
                        &format!("SELECT {OWNER_COLUMNS} FROM owners WHERE id = ?"),
                        &|r: &Row<'_>, _n: usize| owner_row(r),
                        &args![id],
                    )
                    .await?;
                let dirty = current.first().is_none_or(|c| {
                    (
                        &c.first_name,
                        &c.last_name,
                        &c.address,
                        &c.city,
                        &c.telephone,
                    ) != (
                        &owner.first_name,
                        &owner.last_name,
                        &owner.address,
                        &owner.city,
                        &owner.telephone,
                    )
                });
                if dirty {
                    self.jdbc
                        .update(
                            "UPDATE owners SET first_name = ?, last_name = ?, address = ?, \
                             city = ?, telephone = ? WHERE id = ?",
                            &args![
                                owner.first_name.clone(),
                                owner.last_name.clone(),
                                owner.address.clone(),
                                owner.city.clone(),
                                owner.telephone.clone(),
                                id
                            ],
                        )
                        .await?;
                }
                id
            }
        };
        let current_pets = self.pets_of(&[id]).await?.remove(&id).unwrap_or_default();
        for pet in &mut owner.pets {
            let type_id = pet.pet_type.as_ref().map(|t| t.id);
            let pet_id = match pet.id {
                None => {
                    let pet_id: i32 = self
                        .jdbc
                        .query_for_value(
                            "INSERT INTO pets (name, birth_date, type_id, owner_id) \
                             VALUES (?, ?, ?, ?) RETURNING id",
                            &args![pet.name.clone(), pet.birth_date, type_id, id],
                        )
                        .await?;
                    pet.id = Some(pet_id);
                    pet_id
                }
                Some(pet_id) => {
                    let dirty = current_pets
                        .iter()
                        .find(|c| c.id == Some(pet_id))
                        .is_none_or(|c| {
                            (&c.name, &c.birth_date, c.pet_type.as_ref().map(|t| t.id))
                                != (&pet.name, &pet.birth_date, type_id)
                        });
                    if dirty {
                        self.jdbc
                            .update(
                                "UPDATE pets SET name = ?, birth_date = ?, type_id = ?, \
                                 owner_id = ? WHERE id = ?",
                                &args![pet.name.clone(), pet.birth_date, type_id, id, pet_id],
                            )
                            .await?;
                    }
                    pet_id
                }
            };
            for visit in pet.visits.iter_mut().filter(|v| v.id.is_none()) {
                let visit_id: i32 = self
                    .jdbc
                    .query_for_value(
                        "INSERT INTO visits (pet_id, visit_date, description) \
                         VALUES (?, ?, ?) RETURNING id",
                        &args![pet_id, visit.date, visit.description.clone()],
                    )
                    .await?;
                visit.id = Some(visit_id);
            }
        }
        Ok(())
    }
}

/// Spring PetClinic: `PetTypeRepository` (`@Query("SELECT ptype FROM PetType ptype ORDER BY
/// ptype.name")`).
#[repository]
pub struct PetTypeRepository {
    jdbc: Arc<JdbcTemplate>,
}

impl PetTypeRepository {
    /// Spring: `List<PetType> findPetTypes()`.
    #[transactional(read_only)]
    pub async fn find_pet_types(&self) -> Result<Vec<PetType>, DataAccessError> {
        self.jdbc
            .query(
                "SELECT id, name FROM types ORDER BY name",
                &|r: &Row<'_>, _n: usize| {
                    Ok(PetType {
                        id: r.get(0)?,
                        name: r.get::<Option<String>>(1)?.unwrap_or_default(),
                    })
                },
                &[],
            )
            .await
    }
}

/// Spring PetClinic: `VetRepository extends Repository<Vet, Integer>` (`@Transactional(readOnly
/// = true)` finders; the `@Cacheable("vets")` cache is not ported, see the README).
#[repository]
pub struct VetRepository {
    jdbc: Arc<JdbcTemplate>,
}

impl VetRepository {
    async fn with_specialties(
        &self,
        rows: Vec<(i32, String, String)>,
    ) -> Result<Vec<Vet>, DataAccessError> {
        let mut by_vet: HashMap<i32, Vec<Specialty>> = HashMap::new();
        if !rows.is_empty() {
            let specialties = self
                .jdbc
                .query(
                    "SELECT vs.vet_id, s.id, s.name FROM vet_specialties vs \
                     JOIN specialties s ON s.id = vs.specialty_id",
                    &|r: &Row<'_>, _n: usize| {
                        Ok((
                            r.get::<i32>(0)?,
                            Specialty {
                                id: r.get(1)?,
                                name: r.get::<Option<String>>(2)?.unwrap_or_default(),
                                is_new: false,
                            },
                        ))
                    },
                    &[],
                )
                .await?;
            for (vet_id, s) in specialties {
                by_vet.entry(vet_id).or_default().push(s);
            }
        }
        Ok(rows
            .into_iter()
            .map(|(id, first_name, last_name)| {
                let mut specialties = by_vet.remove(&id).unwrap_or_default();
                // Spring: `Vet#getSpecialties` sorts by name.
                specialties.sort_by(|a, b| a.name.cmp(&b.name));
                Vet {
                    first_name,
                    id,
                    last_name,
                    is_new: false,
                    nr_of_specialties: specialties.len(),
                    specialties,
                }
            })
            .collect())
    }

    fn vet_row(r: &Row<'_>) -> Result<(i32, String, String), DataAccessError> {
        Ok((
            r.get(0)?,
            r.get::<Option<String>>(1)?.unwrap_or_default(),
            r.get::<Option<String>>(2)?.unwrap_or_default(),
        ))
    }

    /// Spring: `Collection<Vet> findAll()`.
    #[transactional(read_only)]
    pub async fn find_all(&self) -> Result<Vec<Vet>, DataAccessError> {
        let rows = self
            .jdbc
            .query(
                "SELECT id, first_name, last_name FROM vets",
                &|r: &Row<'_>, _n: usize| Self::vet_row(r),
                &[],
            )
            .await?;
        self.with_specialties(rows).await
    }

    /// Spring: `Page<Vet> findAll(Pageable pageable)` (`page_index` zero based).
    #[transactional(read_only)]
    pub async fn find_all_paged(
        &self,
        page_index: i64,
        size: i64,
    ) -> Result<Page<Vet>, DataAccessError> {
        let rows = self
            .jdbc
            .query(
                "SELECT id, first_name, last_name FROM vets LIMIT ? OFFSET ?",
                &|r: &Row<'_>, _n: usize| Self::vet_row(r),
                &args![size, page_index * size],
            )
            .await?;
        let vets = self.with_specialties(rows).await?;
        let jdbc = self.jdbc.clone();
        page_of(vets, page_index, size, async move {
            jdbc.query_for_i64("SELECT count(*) FROM vets", &[]).await
        })
        .await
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
        let never = async { Err::<i64, _>(DataAccessError::EmptyResult { expected: 1 }) };
        // First page, not full: the total is the content size, no count query.
        let p = page_of(vec![1, 2], 0, 5, never).await.expect("page");
        assert_eq!(p.total_elements, 2);
        // Later page, not full: offset + size.
        let never = async { Err::<i64, _>(DataAccessError::EmptyResult { expected: 1 }) };
        let p = page_of(vec![1], 1, 5, never).await.expect("page");
        assert_eq!(p.total_elements, 6);
        // Full page: count query.
        let p = page_of(vec![1, 2, 3, 4, 5], 0, 5, async { Ok(10) })
            .await
            .expect("page");
        assert_eq!(p.total_pages(), 2);
    }
}
