//! Spring PetClinic, ported to spring-ultrafast.
//!
//! The same application as `spring-projects/spring-petclinic` (Spring Boot, Java): the same
//! routes, templates, validation messages, PostgreSQL schema and data. It is written with the
//! framework's Spring-shaped API: `#[controller]` beans with `#[get_mapping]`/`#[post_mapping]`,
//! `#[repository]`/`#[service]` beans injected by type, `#[transactional]` where Spring uses
//! `@Transactional`, a `#[configuration]` for the data-access beans, a `ViewResolver` bean for
//! the templates and a `#[controller_advice]` for the error page.
//!
//! Module map (Java package -> Rust module):
//! - `model`, `owner.*`, `vet.*` entities -> [`model`]
//! - `OwnerRepository`, `PetTypeRepository`, `VetRepository` -> [`repository`]
//! - `OwnerController`, `PetController`, `VisitController`, `VetController`,
//!   `WelcomeController`, `CrashController` -> [`controller`]
//! - `PetValidator`, `PetTypeFormatter`, Bean Validation -> [`binding`]
//! - `WebConfiguration` (i18n), message bundles -> [`i18n`], [`web`]
//! - Thymeleaf templates -> `templates/` + [`view`]
//! - Spring Boot auto-configuration (data source, tx manager, SQL init, resources) -> [`config`]

pub mod binding;
pub mod config;
pub mod controller;
pub mod error;
pub mod i18n;
#[cfg(test)]
mod it;
pub mod model;
pub mod repository;
pub mod service;
pub mod view;
pub mod web;

use ultrafast::application;

/// Spring PetClinic: `PetClinicApplication` (`@SpringBootApplication`).
#[application]
pub struct PetClinicApplication;
