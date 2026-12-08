//! Domain objects of the PetClinic. Spring PetClinic: `model.BaseEntity`, `model.NamedEntity`,
//! `model.Person`, `owner.Owner`, `owner.Pet`, `owner.PetType`, `owner.Visit`, `vet.Vet`,
//! `vet.Specialty` and `vet.Vets`.
//!
//! The JPA entities become plain structs loaded by the repositories (`crate::repository`).
//! `Option` stands for a nullable Java reference; `id == None` is Spring's `isNew()`.

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};

/// `yyyy-MM-dd`, the `@DateTimeFormat(pattern = "yyyy-MM-dd")` of `Pet.birthDate` / `Visit.date`.
pub fn format_date(d: &NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Java's `String#equalsIgnoreCase`: same length, and every UTF-16 unit equal after upper or
/// lower case mapping.
pub fn equals_ignore_case(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x == y || x.to_uppercase().eq(y.to_uppercase()) || x.to_lowercase().eq(y.to_lowercase())
        })
}

/// Spring PetClinic: `owner.PetType` (`types` table). Printed by its name
/// (`PetTypeFormatter#print`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PetType {
    /// Primary key.
    pub id: i32,
    /// `cat`, `dog`, ...
    pub name: String,
}

/// Spring PetClinic: `owner.Visit` (`visits` table).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visit {
    /// Primary key; `None` until saved.
    pub id: Option<i32>,
    /// `visit_date`.
    pub date: Option<NaiveDate>,
    /// Free text, `@NotBlank @Size(max = 255)`.
    pub description: Option<String>,
}

impl Visit {
    /// Spring: `new Visit()` (dated tomorrow).
    pub fn new_for_tomorrow() -> Visit {
        Visit {
            id: None,
            date: Some(tomorrow()),
            description: None,
        }
    }

    /// The view model (`visit.new`, `visit.date`, ...).
    pub fn to_model(&self) -> Value {
        json!({
            "id": self.id,
            "new": self.id.is_none(),
            "date": self.date.as_ref().map(format_date),
            "description": self.description,
        })
    }
}

/// `LocalDate.now().plusDays(1)`.
pub fn tomorrow() -> NaiveDate {
    let today = chrono::Local::now().date_naive();
    today.succ_opt().unwrap_or(today)
}

/// Spring PetClinic: `owner.Pet` (`pets` table).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pet {
    /// Primary key; `None` until saved.
    pub id: Option<i32>,
    /// `NamedEntity.name`.
    pub name: Option<String>,
    /// `birth_date`.
    pub birth_date: Option<NaiveDate>,
    /// `type_id` (`@ManyToOne`).
    pub pet_type: Option<PetType>,
    /// Visits ordered by date (`@OrderBy("date ASC")`).
    pub visits: Vec<Visit>,
}

impl Pet {
    /// Spring: `BaseEntity#isNew`.
    pub fn is_new(&self) -> bool {
        self.id.is_none()
    }

    /// The view model (`pet.name`, `pet.birthDate`, `pet.type.name`, `pet.visits`, ...).
    pub fn to_model(&self) -> Value {
        json!({
            "id": self.id,
            "new": self.is_new(),
            "name": self.name,
            "birthDate": self.birth_date.as_ref().map(format_date),
            "type": self.pet_type.as_ref().map(|t| json!({ "id": t.id, "name": t.name })),
            "visits": self.visits.iter().map(Visit::to_model).collect::<Vec<_>>(),
        })
    }
}

/// Spring PetClinic: `owner.Owner` (`owners` table) with its pets ordered by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Owner {
    /// Primary key; `None` until saved.
    pub id: Option<i32>,
    /// `@NotBlank @Size(max = 30)`.
    pub first_name: Option<String>,
    /// `@NotBlank @Size(max = 30)`.
    pub last_name: Option<String>,
    /// `@NotBlank @Size(max = 255)`.
    pub address: Option<String>,
    /// `@NotBlank @Size(max = 80)`.
    pub city: Option<String>,
    /// `@NotBlank @Pattern(regexp = "\\d{10}")`.
    pub telephone: Option<String>,
    /// `@OneToMany @OrderBy("name")`.
    pub pets: Vec<Pet>,
}

impl Owner {
    /// Spring: `BaseEntity#isNew`.
    pub fn is_new(&self) -> bool {
        self.id.is_none()
    }

    /// Spring: `Owner#getPet(Integer id)`.
    pub fn get_pet_by_id(&self, id: i32) -> Option<&Pet> {
        self.pets.iter().find(|p| p.id == Some(id))
    }

    /// Spring: `Owner#getPet(String name, boolean ignoreNew)`.
    pub fn get_pet_by_name(&self, name: &str, ignore_new: bool) -> Option<&Pet> {
        self.pets.iter().find(|p| {
            p.name
                .as_deref()
                .is_some_and(|n| equals_ignore_case(n, name))
                && (!ignore_new || !p.is_new())
        })
    }

    /// The view model (`owner.firstName`, `owner.pets`, ...).
    pub fn to_model(&self) -> Value {
        json!({
            "id": self.id,
            "new": self.is_new(),
            "firstName": self.first_name,
            "lastName": self.last_name,
            "address": self.address,
            "city": self.city,
            "telephone": self.telephone,
            "pets": self.pets.iter().map(Pet::to_model).collect::<Vec<_>>(),
        })
    }
}

/// Spring PetClinic: `vet.Specialty`. Serialized like Jackson does (alphabetical properties).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Specialty {
    /// Primary key.
    pub id: i32,
    /// `radiology`, `surgery`, ...
    pub name: String,
    /// `BaseEntity#isNew` (always `false` for loaded rows).
    #[serde(rename = "new")]
    pub is_new: bool,
}

/// Spring PetClinic: `vet.Vet` as Jackson writes it for `GET /vets`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Vet {
    /// `Person.firstName`.
    pub first_name: String,
    /// Primary key.
    pub id: i32,
    /// `Person.lastName`.
    pub last_name: String,
    /// `BaseEntity#isNew`.
    #[serde(rename = "new")]
    pub is_new: bool,
    /// `Vet#getNrOfSpecialties`.
    pub nr_of_specialties: usize,
    /// `Vet#getSpecialties` (sorted by name).
    pub specialties: Vec<Specialty>,
}

impl Vet {
    /// The view model for `vets/vetList`.
    pub fn to_model(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// Spring PetClinic: `vet.Vets`, the `GET /vets` body (`{"vetList": [...]}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Vets {
    /// `Vets#getVetList`.
    pub vet_list: Vec<Vet>,
}

/// Spring Data: `Page<T>` (only what the views use).
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    /// The page content.
    pub content: Vec<T>,
    /// `getTotalElements`.
    pub total_elements: i64,
    /// Requested page size.
    pub size: i64,
}

impl<T> Page<T> {
    /// `getTotalPages`.
    pub fn total_pages(&self) -> i64 {
        if self.size <= 0 {
            1
        } else {
            (self.total_elements + self.size - 1) / self.size
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equals_ignore_case_matches_java() {
        assert!(equals_ignore_case("Leo", "leo"));
        assert!(equals_ignore_case("ÜBER", "über"));
        assert!(!equals_ignore_case("Leo", "Leon"));
    }

    #[test]
    fn total_pages_rounds_up() {
        let p = Page::<i32> {
            content: vec![],
            total_elements: 11,
            size: 5,
        };
        assert_eq!(p.total_pages(), 3);
        let p = Page::<i32> {
            content: vec![],
            total_elements: 0,
            size: 5,
        };
        assert_eq!(p.total_pages(), 0);
    }

    #[test]
    fn owner_finds_pets_by_name_ignoring_case() {
        let owner = Owner {
            pets: vec![Pet {
                id: Some(1),
                name: Some("Leo".into()),
                ..Pet::default()
            }],
            ..Owner::default()
        };
        assert_eq!(
            owner.get_pet_by_name("LEO", true).and_then(|p| p.id),
            Some(1)
        );
        assert!(owner.get_pet_by_id(2).is_none());
    }
}
