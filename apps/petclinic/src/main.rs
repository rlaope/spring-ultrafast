//! `cargo run -p petclinic`: starts the PetClinic on `server.port` (8080).
//!
//! The database comes from `spring.datasource.url` / `.username` / `.password` (the
//! `application.properties` keys of the Java app; `jdbc:postgresql://` URLs work), else
//! `DATABASE_URL`, else the local `ultrafast` database. Run it from `apps/petclinic` (or set
//! `spring.web.resources.static-locations`) so the static assets are found.

use petclinic::PetClinicApplication;

#[tokio::main]
async fn main() {
    if let Err(e) = ultrafast::context::run::<PetClinicApplication>().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
