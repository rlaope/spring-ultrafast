//! End-to-end tests of the PetClinic on PostgreSQL (kept in `src/` because `apps/petclinic/tests/`
//! is reserved for the MockMvc port of the Java controller tests): the whole application context (controllers,
//! repositories, `#[transactional]` service, view resolver, error advice) is started on a
//! fresh database and requests are dispatched in-process (Spring: `@SpringBootTest` +
//! `MockMvc`). Named after the Spring PetClinic tests they follow.
//!
//! Needs PostgreSQL at `DATABASE_URL` (default: the local `ultrafast` database); each test
//! creates its own database `uf_petclinic_test_<n>`.

#![allow(non_snake_case)]

use std::sync::Arc;

use crate::PetClinicApplication;
use bytes::Bytes;
use ultrafast::context::{ApplicationContext, StandardEnvironment};
use ultrafast::jdbc::DataSource;
use ultrafast::tx::{
    PlatformTransactionManager, SharedTransactionManager, with_transaction_manager,
};
use ultrafast_webmvc::web::{HttpHeaders, HttpMethod};
use ultrafast_webmvc::{Dispatcher, Request, Response, build_dispatcher};

fn admin_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| ultrafast::jdbc::DEFAULT_URL.to_string())
}

/// The admin URL with its database name replaced.
fn url_for(db: &str) -> String {
    let base = admin_url();
    let (prefix, rest) = base.rsplit_once('/').expect("database url has a path");
    let query = rest
        .split_once('?')
        .map(|(_, q)| format!("?{q}"))
        .unwrap_or_default();
    format!("{prefix}/{db}{query}")
}

/// One started application. Several contexts are alive at once in this test binary, so every
/// call is scoped to this context's transaction manager (`with_transaction_manager`, as the
/// `ultrafast-tx` registry documents for that case).
struct App {
    ctx: ApplicationContext,
    dispatcher: Dispatcher,
    tm: SharedTransactionManager,
}

impl App {
    async fn start(db: &str) -> App {
        let admin = DataSource::connect(&admin_url())
            .await
            .expect("admin connection");
        let jdbc = ultrafast::jdbc::JdbcTemplate::new(admin);
        jdbc.execute(&format!("DROP DATABASE IF EXISTS {db} WITH (FORCE)"))
            .await
            .expect("drop database");
        jdbc.execute(&format!("CREATE DATABASE {db}"))
            .await
            .expect("create database");
        let env = StandardEnvironment::builder()
            .args([
                format!("--spring.datasource.url={}", url_for(db)),
                "--spring.main.web-application-type=none".to_string(),
                format!(
                    "--spring.web.resources.static-locations={}/static",
                    env!("CARGO_MANIFEST_DIR")
                ),
            ])
            .build()
            .expect("environment");
        let ctx = ApplicationContext::builder()
            .environment(env)
            .application::<PetClinicApplication>()
            .refresh_async()
            .await
            .expect("context starts");
        let dispatcher = build_dispatcher(&ctx, &ctx.get_environment()).expect("dispatcher builds");
        let tm = ctx
            .get_bean::<dyn PlatformTransactionManager>()
            .expect("transaction manager bean");
        App {
            ctx,
            dispatcher,
            tm,
        }
    }

    /// Runs `f` with this application's transaction manager.
    async fn scoped<F: std::future::Future>(&self, f: F) -> F::Output {
        with_transaction_manager(self.tm.clone(), f).await
    }

    async fn dispatch(&self, req: Request) -> Response {
        self.scoped(self.dispatcher.dispatch(req)).await
    }

    async fn get(&self, uri: &str) -> Response {
        self.dispatch(Request::get(uri)).await
    }

    async fn get_with(&self, uri: &str, headers: &[(&str, &str)]) -> Response {
        let mut h = HttpHeaders::new();
        for (k, v) in headers {
            h.add(*k, *v);
        }
        self.dispatch(Request::new(HttpMethod::GET, uri, h, Bytes::new()))
            .await
    }

    async fn post_form(&self, uri: &str, body: &str) -> Response {
        let mut h = HttpHeaders::new();
        h.add("Content-Type", "application/x-www-form-urlencoded");
        self.dispatch(Request::new(
            HttpMethod::POST,
            uri,
            h,
            Bytes::from(body.to_string()),
        ))
        .await
    }

    async fn stop(self) {
        self.ctx.close_async().await;
    }
}

fn header<'a>(res: &'a Response, name: &str) -> Option<&'a str> {
    res.headers().get_first(name)
}

/// Spring PetClinic `OwnerControllerTests#testInitCreationForm` and
/// `#testProcessCreationFormSuccess` / `#testProcessCreationFormHasErrors`, plus the flash
/// message on the redirect target.
#[tokio::test(flavor = "multi_thread")]
async fn owner_controller_tests__creation_form_success_and_errors() {
    let app = App::start("uf_petclinic_test_1").await;

    let form = app.get("/owners/new").await;
    assert_eq!(form.status().value(), 200);
    assert!(form.body_text().contains("id=\"add-owner-form\""));

    let invalid = app
        .post_form(
            "/owners/new",
            "firstName=Joe&lastName=Bloggs&address=&city=London&telephone=12ab",
        )
        .await;
    assert_eq!(invalid.status().value(), 200);
    let html = invalid.body_text();
    assert!(html.contains("must not be blank"), "{html}");
    assert!(html.contains("Telephone must be a 10-digit number"));

    let created = app
        .post_form(
            "/owners/new",
            "firstName=Joe&lastName=Bloggs&address=123+Caramel+Street&city=London&telephone=1316761638",
        )
        .await;
    assert_eq!(created.status().value(), 302);
    let location = header(&created, "Location").expect("redirect").to_string();
    assert!(location.starts_with("/owners/11;jsessionid="), "{location}");
    let cookie = header(&created, "Set-Cookie").expect("session cookie");
    let session = cookie
        .trim_start_matches("JSESSIONID=")
        .split(';')
        .next()
        .expect("id")
        .to_string();

    let page = app
        .get_with(
            "/owners/11",
            &[("Cookie", &format!("JSESSIONID={session}"))],
        )
        .await;
    assert_eq!(page.status().value(), 200);
    let html = page.body_text();
    assert!(html.contains("New Owner Created"));
    assert!(html.contains("<td><b>Joe Bloggs</b></td>"));
    app.stop().await;
}

/// Spring PetClinic `OwnerControllerTests#testProcessFindFormSuccess`,
/// `#testProcessFindFormByLastName` and `#testProcessFindFormNoOwnersFound`.
#[tokio::test(flavor = "multi_thread")]
async fn owner_controller_tests__find_form() {
    let app = App::start("uf_petclinic_test_2").await;

    let all = app.get("/owners?page=1").await;
    assert_eq!(all.status().value(), 200);
    assert!(all.body_text().contains("<span>pages</span>"));

    let one = app.get("/owners?page=1&lastName=Franklin").await;
    assert_eq!(one.status().value(), 302);
    assert_eq!(header(&one, "Location"), Some("/owners/1"));

    let none = app.get("/owners?page=1&lastName=Unknown+Surname").await;
    assert_eq!(none.status().value(), 200);
    assert!(none.body_text().contains("<p>has not been found</p>"));

    let davis = app.get("/owners?lastName=Davis").await;
    let html = davis.body_text();
    assert!(html.contains("Betty Davis") && html.contains("Harold Davis"));
    app.stop().await;
}

/// Spring PetClinic `PetControllerTests#testProcessCreationFormSuccess` and
/// `#testProcessCreationFormHasErrors` (duplicate name), and `VisitControllerTests`.
#[tokio::test(flavor = "multi_thread")]
async fn pet_and_visit_controller_tests__create_pet_and_visit() {
    let app = App::start("uf_petclinic_test_3").await;

    let duplicate = app
        .post_form(
            "/owners/1/pets/new",
            "name=Leo&birthDate=2015-02-12&type=cat",
        )
        .await;
    assert_eq!(duplicate.status().value(), 200);
    assert!(duplicate.body_text().contains("is already in use"));

    let created = app
        .post_form(
            "/owners/1/pets/new",
            "name=Betty&birthDate=2015-02-12&type=hamster",
        )
        .await;
    assert_eq!(created.status().value(), 302);

    let owner = app.get("/owners/1").await.body_text();
    assert!(owner.contains("<dd>Betty</dd>"), "{owner}");
    assert!(owner.contains("<dd>hamster</dd>"));

    let past = app
        .post_form(
            "/owners/6/pets/7/visits/new",
            "date=2020-01-01&description=x",
        )
        .await;
    assert!(
        past.body_text()
            .contains("Visit date must be in the future")
    );

    let booked = app
        .post_form(
            "/owners/6/pets/7/visits/new",
            "date=2099-02-03&description=Visit+Description",
        )
        .await;
    assert_eq!(booked.status().value(), 302);
    let owner6 = app.get("/owners/6").await.body_text();
    assert!(owner6.contains("<td>2099-02-03</td>"));
    assert!(owner6.contains("<td>Visit Description</td>"));
    app.stop().await;
}

/// Spring PetClinic `VetControllerTests#testShowVetListHtml` / `#testShowResourcesVetList`,
/// `CrashControllerIntegrationTests` (JSON and HTML error) and `WelcomeControllerTests`.
#[tokio::test(flavor = "multi_thread")]
async fn vet_crash_and_welcome_controller_tests() {
    let app = App::start("uf_petclinic_test_4").await;

    let json = app.get("/vets").await;
    assert_eq!(json.status().value(), 200);
    let v: serde_json::Value = serde_json::from_slice(json.body()).expect("json");
    assert_eq!(v["vetList"].as_array().map(Vec::len), Some(6));
    assert_eq!(v["vetList"][2]["specialties"][0]["name"], "dentistry");

    let html = app.get("/vets.html").await.body_text();
    assert!(html.contains("<td>James Carter</td>"));

    let crash = app.get("/oups").await;
    assert_eq!(crash.status().value(), 500);
    let body: serde_json::Value = serde_json::from_slice(crash.body()).expect("json");
    assert_eq!(body["error"], "Internal Server Error");
    assert_eq!(body["path"], "/oups");

    let page = app.get_with("/oups", &[("Accept", "text/html")]).await;
    assert_eq!(page.status().value(), 500);
    assert!(page.body_text().contains("Something happened..."));

    let welcome = app.get("/").await.body_text();
    assert!(welcome.contains("<h2>Welcome</h2>"));
    app.stop().await;
}

/// The `#[transactional]` service rolls back: a visit for a pet of another owner is rejected
/// before anything is written, and the owner's data is unchanged.
#[tokio::test(flavor = "multi_thread")]
async fn clinic_service_rolls_back_on_error() {
    let app = App::start("uf_petclinic_test_5").await;
    let svc = app
        .ctx
        .get_bean::<crate::service::ClinicService>()
        .expect("service bean");
    let owners = app
        .ctx
        .get_bean::<crate::repository::OwnerRepository>()
        .expect("repository bean");
    let owner = app
        .scoped(owners.find_by_id(1))
        .await
        .expect("query")
        .expect("owner 1");
    let err = app
        .scoped(svc.add_visit(owner, 7, crate::model::Visit::new_for_tomorrow()))
        .await
        .expect_err("pet 7 belongs to owner 6");
    assert!(err.to_string().contains("Invalid Pet identifier"));
    let again = app
        .scoped(owners.find_by_id(1))
        .await
        .expect("query")
        .expect("owner 1");
    assert_eq!(again.pets.iter().map(|p| p.visits.len()).sum::<usize>(), 0);
    let _: Arc<crate::view::TemplateViewResolver> = app.ctx.get_bean().expect("view resolver bean");
    app.stop().await;
}
