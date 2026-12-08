//! Write use cases that span several rows. In the Java PetClinic these run inside the
//! repository's `@Transactional` `save`/`saveAndFlush`; here they sit in a `@Service` with
//! `#[transactional]` methods, so loading the owner, adding the pet or visit and writing it
//! back happen in one transaction (rolled back on any error).

use std::sync::Arc;

use ultrafast::jdbc::DataAccessError;
use ultrafast::service;
use ultrafast::tx::transactional;

use crate::model::{Owner, Pet, Visit};
use crate::repository::OwnerRepository;

/// Spring: a `@Service` facade over the repositories (the classic PetClinic's
/// `ClinicService`).
#[service]
pub struct ClinicService {
    owners: Arc<OwnerRepository>,
}

impl ClinicService {
    /// Spring PetClinic `PetController#processCreationForm`: `owner.addPet(pet)` +
    /// `owners.saveAndFlush(owner)`.
    #[transactional]
    pub async fn add_pet(&self, mut owner: Owner, pet: Pet) -> Result<Owner, DataAccessError> {
        owner.pets.push(pet);
        self.owners.save(&mut owner).await?;
        Ok(owner)
    }

    /// Spring PetClinic `PetController#updatePetDetails`: copy name, birth date and type onto
    /// the managed pet (or add it), then `saveAndFlush`.
    #[transactional]
    pub async fn update_pet(&self, mut owner: Owner, pet: Pet) -> Result<Owner, DataAccessError> {
        match owner
            .pets
            .iter_mut()
            .find(|p| p.id.is_some() && p.id == pet.id)
        {
            Some(existing) => {
                existing.name = pet.name;
                existing.birth_date = pet.birth_date;
                existing.pet_type = pet.pet_type;
            }
            None => owner.pets.push(pet),
        }
        self.owners.save(&mut owner).await?;
        Ok(owner)
    }

    /// Spring PetClinic `VisitController#processNewVisitForm`: `owner.addVisit(petId, visit)` +
    /// `owners.save(owner)`.
    #[transactional]
    pub async fn add_visit(
        &self,
        mut owner: Owner,
        pet_id: i32,
        visit: Visit,
    ) -> Result<Owner, DataAccessError> {
        let pet = owner
            .pets
            .iter_mut()
            .find(|p| p.id == Some(pet_id))
            .ok_or_else(|| {
                DataAccessError::InvalidDataAccessApiUsage("Invalid Pet identifier!".into())
            })?;
        pet.visits.push(visit);
        self.owners.save(&mut owner).await?;
        Ok(owner)
    }
}
