//! The controllers. One Rust controller per Spring PetClinic controller, same routes and the
//! same flow (model attributes, validation, redirects and flash messages):
//! `OwnerController`, `PetController`, `VisitController`, `VetController`,
//! `WelcomeController` and `CrashController`.

use std::sync::Arc;

use serde_json::{Value, json};
use ultrafast_webmvc::controller;

use crate::binding::{BindingResult, bind_owner, bind_pet, bind_visit, form_model};
use crate::error::PetclinicError;
use crate::model::{Owner, Pet, PetType, Vets, Visit, format_date, tomorrow};
use crate::repository::{OwnerRepository, PetTypeRepository, VetRepository};
use crate::service::ClinicService;
use crate::web::{View, WebRequest};

/// `Result` of a controller method; errors become the error page (`crate::error`).
pub type ViewResult = Result<View, PetclinicError>;

const VIEWS_OWNER_CREATE_OR_UPDATE_FORM: &str = "owners/createOrUpdateOwnerForm";
const VIEWS_PETS_CREATE_OR_UPDATE_FORM: &str = "pets/createOrUpdatePetForm";
const VIEWS_VISIT_FORM: &str = "pets/createOrUpdateVisitForm";

/// The exception message of the Java controllers for an unknown owner.
fn owner_not_found(owner_id: i32) -> PetclinicError {
    PetclinicError::IllegalArgument(format!(
        "Owner not found with id: {owner_id}. Please ensure the ID is correct "
    ))
}

fn owner_form(owner: &Owner, result: &BindingResult) -> Value {
    form_model(
        &[
            ("firstName", owner.first_name.clone()),
            ("lastName", owner.last_name.clone()),
            ("address", owner.address.clone()),
            ("city", owner.city.clone()),
            ("telephone", owner.telephone.clone()),
        ],
        result,
    )
}

fn owner_form_view(web: &WebRequest, owner: &Owner, result: &BindingResult) -> View {
    web.view(VIEWS_OWNER_CREATE_OR_UPDATE_FORM)
        .add_attribute("owner", owner.to_model())
        .add_attribute("form", owner_form(owner, result))
}

/// Spring PetClinic: `OwnerController`.
#[controller]
pub struct OwnerController {
    owners: Arc<OwnerRepository>,
}

#[controller]
impl OwnerController {
    /// `@ModelAttribute("owner") findOwner(@PathVariable(required = false) Integer ownerId)`.
    async fn find_owner(&self, owner_id: i32) -> Result<Owner, PetclinicError> {
        self.owners.find_by_id(owner_id).await?.ok_or_else(|| {
            PetclinicError::IllegalArgument(format!(
                "Owner not found with id: {owner_id}. Please ensure the ID is correct and the \
                 owner exists in the database."
            ))
        })
    }

    /// `GET /owners/new`.
    #[get_mapping("/owners/new")]
    async fn init_creation_form(&self, web: WebRequest) -> ViewResult {
        Ok(owner_form_view(
            &web,
            &Owner::default(),
            &BindingResult::default(),
        ))
    }

    /// `POST /owners/new` with `@Valid Owner owner`.
    #[post_mapping("/owners/new")]
    async fn process_creation_form(&self, web: WebRequest) -> ViewResult {
        let (mut owner, result) = bind_owner(&web, Owner::default());
        if result.has_errors() {
            return Ok(owner_form_view(&web, &owner, &result)
                .add_flash_attribute("error", "There was an error in creating the owner."));
        }
        self.owners.save(&mut owner).await?;
        Ok(web
            .redirect(&format!("/owners/{}", owner.id.unwrap_or_default()))
            .add_flash_attribute("message", "New Owner Created"))
    }

    /// `GET /owners/find`.
    #[get_mapping("/owners/find")]
    async fn init_find_form(&self, web: WebRequest) -> ViewResult {
        Ok(find_owners_view(&web, "", &[]))
    }

    /// `GET /owners?lastName=&page=`: one match redirects to it, several are listed with
    /// paging (5 per page), none shows the search form with an error.
    #[get_mapping("/owners")]
    async fn process_find_form(
        &self,
        web: WebRequest,
        #[request_param(default_value = "1")] page: i32,
    ) -> ViewResult {
        // `Owner owner` is bound from the request: a missing `lastName` stays null.
        let last_name = web.param("lastName").map(str::to_string);
        let last_name = last_name.map(|s| strip(&s)).unwrap_or_default();
        let page_index = i64::from(page.max(1)) - 1;
        let results = self
            .owners
            .find_by_last_name_starting_with(&last_name, page_index, 5)
            .await?;
        if page < 1 || i64::from(page) > results.total_pages().max(1) {
            let mut redirect = web.redirect("/owners").add_attribute("page", 1);
            if !last_name.is_empty() {
                redirect = redirect.add_attribute("lastName", last_name);
            }
            return Ok(redirect);
        }
        if results.content.is_empty() {
            let raw = web.param("lastName").unwrap_or("").to_string();
            let not_found = crate::i18n::message("notFound", web.lang())
                .unwrap_or_else(|| "not found".to_string());
            return Ok(find_owners_view(&web, &raw, &[not_found]));
        }
        if results.total_elements == 1 {
            let id = results.content[0].id.unwrap_or_default();
            return Ok(web.redirect(&format!("/owners/{id}")));
        }
        Ok(web
            .view("owners/ownersList")
            .add_attribute("currentPage", page)
            .add_attribute("totalPages", results.total_pages())
            .add_attribute("totalItems", results.total_elements)
            .add_attribute(
                "listOwners",
                Value::Array(results.content.iter().map(Owner::to_model).collect()),
            ))
    }

    /// `GET /owners/{ownerId}/edit`.
    #[get_mapping("/owners/{ownerId}/edit")]
    async fn init_update_owner_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
    ) -> ViewResult {
        let owner = self.find_owner(owner_id).await?;
        Ok(owner_form_view(&web, &owner, &BindingResult::default()))
    }

    /// `POST /owners/{ownerId}/edit` with `@Valid Owner owner`.
    #[post_mapping("/owners/{ownerId}/edit")]
    async fn process_update_owner_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
    ) -> ViewResult {
        let current = self.find_owner(owner_id).await?;
        let (mut owner, result) = bind_owner(&web, current);
        if result.has_errors() {
            return Ok(owner_form_view(&web, &owner, &result)
                .add_flash_attribute("error", "There was an error in updating the owner."));
        }
        owner.id = Some(owner_id);
        self.owners.save(&mut owner).await?;
        Ok(web
            .redirect(&format!("/owners/{owner_id}"))
            .add_flash_attribute("message", "Owner Values Updated"))
    }

    /// `GET /owners/{ownerId}`.
    #[get_mapping("/owners/{ownerId}")]
    async fn show_owner(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
    ) -> ViewResult {
        let owner = self
            .owners
            .find_by_id(owner_id)
            .await?
            .ok_or_else(|| owner_not_found(owner_id))?;
        Ok(web
            .view("owners/ownerDetails")
            .add_attribute("owner", owner.to_model()))
    }
}

/// Java's `String#strip` (Unicode whitespace on both ends).
fn strip(s: &str) -> String {
    s.trim().to_string()
}

fn find_owners_view(web: &WebRequest, last_name: &str, errors: &[String]) -> View {
    let form = json!({ "values": { "lastName": crate::web::html_escape(last_name) } });
    web.view("owners/findOwners")
        .add_attribute("form", form)
        .add_attribute("all_errors", json!(errors))
}

fn pet_form_view(
    web: &WebRequest,
    owner: &Owner,
    pet: &Pet,
    types: &[PetType],
    result: &BindingResult,
) -> View {
    let mut form = form_model(
        &[
            ("name", pet.name.clone()),
            ("birthDate", pet.birth_date.as_ref().map(format_date)),
        ],
        result,
    );
    form["selected"] = json!(pet.pet_type.as_ref().map(|t| t.name.clone()));
    web.view(VIEWS_PETS_CREATE_OR_UPDATE_FORM)
        .add_attribute("owner", owner.to_model())
        .add_attribute("pet", pet.to_model())
        .add_attribute("form", form)
        .add_attribute(
            "types",
            json!(types.iter().map(|t| t.name.clone()).collect::<Vec<_>>()),
        )
}

/// Spring PetClinic: `PetController` (`@RequestMapping("/owners/{ownerId}")`).
#[controller]
#[request_mapping("/owners/{ownerId}")]
pub struct PetController {
    owners: Arc<OwnerRepository>,
    types: Arc<PetTypeRepository>,
    clinic: Arc<ClinicService>,
}

#[controller]
impl PetController {
    /// `@ModelAttribute("owner") findOwner(@PathVariable int ownerId)`.
    async fn find_owner(&self, owner_id: i32) -> Result<Owner, PetclinicError> {
        self.owners
            .find_by_id(owner_id)
            .await?
            .ok_or_else(|| owner_not_found(owner_id))
    }

    /// `GET /owners/{ownerId}/pets/new`.
    #[get_mapping("/pets/new")]
    async fn init_creation_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
    ) -> ViewResult {
        let owner = self.find_owner(owner_id).await?;
        let types = self.types.find_pet_types().await?;
        Ok(pet_form_view(
            &web,
            &owner,
            &Pet::default(),
            &types,
            &BindingResult::default(),
        ))
    }

    /// `POST /owners/{ownerId}/pets/new`.
    #[post_mapping("/pets/new")]
    async fn process_creation_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
    ) -> ViewResult {
        let owner = self.find_owner(owner_id).await?;
        let types = self.types.find_pet_types().await?;
        let (pet, mut result) = bind_pet(&web, Pet::default(), &types);
        let lang = web.lang().to_string();
        if let Some(name) = pet.name.as_deref().filter(|n| !n.trim().is_empty()) {
            if pet.is_new() && owner.get_pet_by_name(name, true).is_some() {
                result.reject_value("name", "duplicate", "already exists", &lang);
            }
        }
        if pet
            .birth_date
            .is_some_and(|d| d > chrono::Local::now().date_naive())
        {
            result.reject_value("birthDate", "typeMismatch.birthDate", "", &lang);
        }
        if result.has_errors() {
            return Ok(pet_form_view(&web, &owner, &pet, &types, &result));
        }
        self.clinic.add_pet(owner, pet).await?;
        Ok(web
            .redirect(&format!("/owners/{owner_id}"))
            .add_flash_attribute("message", "New Pet has been Added"))
    }

    /// `GET /owners/{ownerId}/pets/{petId}/edit`.
    #[get_mapping("/pets/{petId}/edit")]
    async fn init_update_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
        #[path_variable("petId")] pet_id: i32,
    ) -> ViewResult {
        let owner = self.find_owner(owner_id).await?;
        let types = self.types.find_pet_types().await?;
        // `owner.getPet(petId)` is null for a pet of another owner; the view then fails.
        let pet = owner
            .get_pet_by_id(pet_id)
            .cloned()
            .ok_or_else(|| PetclinicError::Runtime(format!("Pet with id {pet_id} not found")))?;
        Ok(pet_form_view(
            &web,
            &owner,
            &pet,
            &types,
            &BindingResult::default(),
        ))
    }

    /// `POST /owners/{ownerId}/pets/{petId}/edit`.
    #[post_mapping("/pets/{petId}/edit")]
    async fn process_update_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
        #[path_variable("petId")] pet_id: i32,
    ) -> ViewResult {
        let owner = self.find_owner(owner_id).await?;
        let types = self.types.find_pet_types().await?;
        let loaded = owner
            .get_pet_by_id(pet_id)
            .cloned()
            .ok_or_else(|| PetclinicError::Runtime(format!("Pet with id {pet_id} not found")))?;
        let (pet, mut result) = bind_pet(&web, loaded, &types);
        let lang = web.lang().to_string();
        if let Some(name) = pet.name.as_deref().filter(|n| !n.trim().is_empty()) {
            if let Some(existing) = owner.get_pet_by_name(name, false) {
                if existing.id != pet.id {
                    result.reject_value("name", "duplicate", "already exists", &lang);
                }
            }
        }
        if pet
            .birth_date
            .is_some_and(|d| d > chrono::Local::now().date_naive())
        {
            result.reject_value("birthDate", "typeMismatch.birthDate", "", &lang);
        }
        if result.has_errors() {
            return Ok(pet_form_view(&web, &owner, &pet, &types, &result));
        }
        self.clinic.update_pet(owner, pet).await?;
        Ok(web
            .redirect(&format!("/owners/{owner_id}"))
            .add_flash_attribute("message", "Pet details has been edited"))
    }
}

fn visit_form_view(
    web: &WebRequest,
    owner: &Owner,
    pet: &Pet,
    visit: &Visit,
    result: &BindingResult,
) -> View {
    let form = form_model(
        &[
            ("date", visit.date.as_ref().map(format_date)),
            ("description", visit.description.clone()),
        ],
        result,
    );
    web.view(VIEWS_VISIT_FORM)
        .add_attribute("owner", owner.to_model())
        .add_attribute("pet", pet.to_model())
        .add_attribute("visit", visit.to_model())
        .add_attribute("form", form)
        .add_attribute("minVisitDate", format_date(&tomorrow()))
}

/// Spring PetClinic: `VisitController`.
#[controller]
pub struct VisitController {
    owners: Arc<OwnerRepository>,
    clinic: Arc<ClinicService>,
}

#[controller]
impl VisitController {
    /// `@ModelAttribute("visit") loadPetWithVisit(ownerId, petId, model)`.
    async fn load_pet(&self, owner_id: i32, pet_id: i32) -> Result<(Owner, Pet), PetclinicError> {
        let owner = self
            .owners
            .find_by_id(owner_id)
            .await?
            .ok_or_else(|| owner_not_found(owner_id))?;
        let pet = owner.get_pet_by_id(pet_id).cloned().ok_or_else(|| {
            PetclinicError::IllegalArgument(format!(
                "Pet with id {pet_id} not found for owner with id {owner_id}."
            ))
        })?;
        Ok((owner, pet))
    }

    /// `GET /owners/{ownerId}/pets/{petId}/visits/new`.
    #[get_mapping("/owners/{ownerId}/pets/{petId}/visits/new")]
    async fn init_new_visit_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
        #[path_variable("petId")] pet_id: i32,
    ) -> ViewResult {
        let (owner, pet) = self.load_pet(owner_id, pet_id).await?;
        let visit = Visit::new_for_tomorrow();
        Ok(visit_form_view(
            &web,
            &owner,
            &pet,
            &visit,
            &BindingResult::default(),
        ))
    }

    /// `POST /owners/{ownerId}/pets/{petId}/visits/new` with `@Valid Visit visit`.
    #[post_mapping("/owners/{ownerId}/pets/{petId}/visits/new")]
    async fn process_new_visit_form(
        &self,
        web: WebRequest,
        #[path_variable("ownerId")] owner_id: i32,
        #[path_variable("petId")] pet_id: i32,
    ) -> ViewResult {
        let (owner, pet) = self.load_pet(owner_id, pet_id).await?;
        let (visit, mut result) = bind_visit(&web, Visit::new_for_tomorrow());
        if visit
            .date
            .is_some_and(|d| d <= chrono::Local::now().date_naive())
        {
            result.reject_value("date", "typeMismatch.visitDate", "", web.lang());
        }
        if result.has_errors() {
            return Ok(visit_form_view(&web, &owner, &pet, &visit, &result));
        }
        self.clinic.add_visit(owner, pet_id, visit).await?;
        Ok(web
            .redirect(&format!("/owners/{owner_id}"))
            .add_flash_attribute("message", "Your visit has been booked"))
    }
}

/// Spring PetClinic: `VetController`.
#[controller]
pub struct VetController {
    vets: Arc<VetRepository>,
}

#[controller]
impl VetController {
    /// `GET /vets.html?page=` (5 per page).
    #[get_mapping("/vets.html")]
    async fn show_vet_list(
        &self,
        web: WebRequest,
        #[request_param(default_value = "1")] page: i32,
    ) -> ViewResult {
        let paginated = self
            .vets
            .find_all_paged(i64::from(page.max(1)) - 1, 5)
            .await?;
        if page < 1 || i64::from(page) > paginated.total_pages().max(1) {
            return Ok(web.redirect("/vets.html").add_attribute("page", 1));
        }
        Ok(web
            .view("vets/vetList")
            .add_attribute("currentPage", page)
            .add_attribute("totalPages", paginated.total_pages())
            .add_attribute("totalItems", paginated.total_elements)
            .add_attribute(
                "listVets",
                Value::Array(paginated.content.iter().map(|v| v.to_model()).collect()),
            ))
    }

    /// `GET /vets`: `@ResponseBody Vets` as JSON.
    #[get_mapping("/vets")]
    #[response_body]
    async fn show_resources_vet_list(&self) -> Result<Vets, PetclinicError> {
        Ok(Vets {
            vet_list: self.vets.find_all().await?,
        })
    }
}

/// Spring PetClinic: `WelcomeController`.
#[controller]
pub struct WelcomeController;

#[controller]
impl WelcomeController {
    /// `GET /`.
    #[get_mapping("/")]
    async fn welcome(&self, web: WebRequest) -> ViewResult {
        Ok(web.view("welcome"))
    }
}

/// Spring PetClinic: `CrashController`.
#[controller]
pub struct CrashController;

#[controller]
impl CrashController {
    /// `GET /oups`: always fails, to show the error page.
    #[get_mapping("/oups")]
    async fn trigger_exception(&self) -> ViewResult {
        Err(PetclinicError::Runtime(
            "Expected: controller used to showcase what happens when an exception is thrown".into(),
        ))
    }
}
