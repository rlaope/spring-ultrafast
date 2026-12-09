//! Hand-ported PetClinic plus the native Actuator auto-configuration.

use std::{error::Error, path::Path};
use ultrafast_actuator::{info_resources, register};
use ultrafast_boot::{BootEnvironment, Plan, SpringApplication, WebApplication};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let directory = std::env::var("PETCLINIC_METADATA_DIR")?;
    let directory = Path::new(&directory);
    let build = std::fs::read_to_string(directory.join("META-INF/build-info.properties"))?;
    let git = std::fs::read_to_string(directory.join("git.properties"))?;
    let plan = register(
        Plan::new().web(WebApplication::Servlet),
        "application.properties",
        1,
    );
    let app = SpringApplication::new(plan)
        .environment(BootEnvironment::new().args(std::env::args().skip(1)))
        .application::<petclinic::PetClinicApplication>()
        .configure(move |builder| {
            Ok(builder.register_definition(info_resources(Some(&build), Some(&git))))
        })
        .run_servlet()
        .await?;
    app.serve(std::future::pending()).await?;
    Ok(())
}
