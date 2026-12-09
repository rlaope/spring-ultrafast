//! `cargo run -p petclinic`: starts the PetClinic on `server.port` (8080).
//!
//! The database comes from `spring.datasource.url` / `.username` / `.password` (the
//! `application.properties` keys of the Java app; `jdbc:postgresql://` URLs work), else
//! `DATABASE_URL`, else the local `ultrafast` database. Run it from `apps/petclinic` (or set
//! `spring.web.resources.static-locations`) so the static assets are found.
//! Pass `--spring.profiles.active=default` to run the Java app's embedded H2 profile
//! through Boot's JDBC auto-configuration, without an external database.

use petclinic::PetClinicApplication;

#[tokio::main]
async fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = if args
        .iter()
        .any(|arg| arg == "--spring.profiles.active=default")
    {
        run_default(args).await
    } else {
        ultrafast::context::run_with_args::<PetClinicApplication, _, _>(args)
            .await
            .map_err(Into::into)
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

async fn run_default(args: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    use ultrafast::boot::{
        BootEnvironment, Plan, Source, SpringApplication,
        jdbc::{SqlResources, register},
    };
    let resources = SqlResources::new()
        .packaged(
            "db/h2/schema.sql",
            include_str!("../../../crates/ultrafast-jdbc/tests/h2-fixtures/petclinic-schema.sql"),
        )
        .packaged(
            "db/h2/data.sql",
            include_str!("../../../crates/ultrafast-jdbc/tests/h2-fixtures/petclinic-data.sql"),
        );
    let environment = BootEnvironment::new()
        .source(
            Source::Defaults,
            [
                (
                    "spring.sql.init.schema-locations",
                    "classpath*:db/h2/schema.sql",
                ),
                (
                    "spring.sql.init.data-locations",
                    "classpath*:db/h2/data.sql",
                ),
                ("spring.main.banner-mode", "off"),
            ],
        )
        .args(args);
    let context = SpringApplication::new(register(Plan::new(), resources))
        .environment(environment)
        .application::<PetClinicApplication>()
        .configure(|builder| {
            Ok(builder
                .exclude("petclinic::config::DataConfig")
                .exclude("petclinic::config::SqlInitializer"))
        })
        .run()
        .await?;
    context.register_shutdown_hook().await;
    Ok(())
}
