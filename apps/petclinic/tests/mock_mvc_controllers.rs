//! Spring PetClinic controller ports; see `PORTS.md` for HTTP-level assertion boundaries.
#![allow(non_snake_case)]

use std::future::Future;

use petclinic::PetClinicApplication;
use petclinic::config::{DATA_SQL, SCHEMA_SQL};
use ultrafast::context::{ApplicationContext, StandardEnvironment};
use ultrafast::jdbc::{DEFAULT_URL, DataSource, JdbcTemplate};
use ultrafast_test::{
    MockMvc, MvcResult, RequestBuilder, content, eq, get, json_path, post, redirected_url, status,
};

async fn with_clinic<F, Fut>(test: F)
where
    F: FnOnce(MockMvc) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    with_clinic_at(&database_url(), test)
        .await
        .expect("run PetClinic test");
}

fn database_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

async fn create_isolated_schema(jdbc: &JdbcTemplate) -> String {
    let mut nonce = [0; 8];
    getrandom::getrandom(&mut nonce).expect("random PostgreSQL schema name");
    let schema = format!("uf_t17_{:016x}", u64::from_ne_bytes(nonce));
    jdbc.execute(&format!("CREATE SCHEMA {schema}"))
        .await
        .expect("create isolated PetClinic schema");
    schema
}

async fn drop_isolated_schema(jdbc: &JdbcTemplate, schema: &str) {
    jdbc.execute(&format!("DROP SCHEMA {schema} CASCADE"))
        .await
        .expect("drop the schema created by this test");
}

async fn with_clinic_at<F, Fut>(base: &str, test: F) -> Result<(), ultrafast::core::BoxError>
where
    F: FnOnce(MockMvc) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut url = url::Url::parse(base)?;
    let admin = DataSource::connect(url.as_str()).await?;
    let jdbc = JdbcTemplate::new(admin.clone());
    let schema = create_isolated_schema(&jdbc).await;

    // SQLx decodes the query and applies startup options in order. Keep unrelated options
    // intact and apply our generated search_path last, before any URL fragment.
    url.query_pairs_mut()
        .append_pair("options[search_path]", &schema);
    let result = run_clinic(url.as_str(), &schema, test).await;

    drop_isolated_schema(&jdbc, &schema).await;
    admin.pool().close().await;
    result
}

async fn verify_schema(
    connection: &mut sqlx::PgConnection,
    expected: &str,
) -> Result<(), ultrafast::core::BoxError> {
    let actual: Option<String> = sqlx::query_scalar("SELECT current_schema()::text")
        .fetch_one(connection)
        .await?;
    if actual.as_deref() != Some(expected) {
        return Err(
            format!("PetClinic current_schema() is {actual:?}; expected {expected}").into(),
        );
    }
    Ok(())
}

async fn seed_clinic(pool: &sqlx::PgPool, schema: &str) -> Result<(), ultrafast::core::BoxError> {
    let mut transaction = pool.begin().await?;
    // Do not run either script until this exact connection is known to be isolated.
    verify_schema(&mut transaction, schema).await?;
    for script in [SCHEMA_SQL, DATA_SQL] {
        sqlx::raw_sql(script).execute(&mut *transaction).await?;
    }
    transaction.commit().await?;
    Ok(())
}

async fn run_clinic<F, Fut>(
    url: &str,
    schema: &str,
    test: F,
) -> Result<(), ultrafast::core::BoxError>
where
    F: FnOnce(MockMvc) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let fixture = DataSource::connect(url).await?;
    let loaded = seed_clinic(fixture.pool(), schema).await;
    fixture.pool().close().await;
    loaded?;
    let env = StandardEnvironment::builder()
        .args([
            format!("--spring.datasource.url={url}"),
            "--spring.main.web-application-type=none".into(),
            "--spring.sql.init.mode=never".into(),
            format!(
                "--spring.web.resources.static-locations={}/static",
                env!("CARGO_MANIFEST_DIR")
            ),
        ])
        .build()?;
    let context = ApplicationContext::builder()
        .environment(env)
        .application::<PetClinicApplication>()
        .refresh_async()
        .await?;
    let outcome = async {
        // The application uses a separate pool; check its connection before serving requests.
        let data_source = context.get_bean::<DataSource>()?;
        {
            let mut connection = data_source.pool().acquire().await?;
            verify_schema(&mut connection, schema).await?;
        }
        let mvc = MockMvc::from_context(&context)?;
        // Joining the assertion task on panic still lets us close the context and drop only
        // the schema created by this test.
        tokio::spawn(test(mvc)).await.map_err(Into::into)
    }
    .await;
    context.close_async().await;
    outcome
}

async fn perform(mvc: &MockMvc, request: RequestBuilder) -> MvcResult {
    mvc.perform(request).await.expect("valid MockMvc request")
}

fn owner_form(path: &str, address: &str, city: &str, telephone: &str) -> RequestBuilder {
    post(path).form_fields([
        ("firstName", "Joe"),
        ("lastName", "Bloggs"),
        ("address", address),
        ("city", city),
        ("telephone", telephone),
    ])
}

const PET_NEW: &str = "/owners/1/pets/new";
const PET_EDIT: &str = "/owners/1/pets/1/edit";
const VISIT: &str = "/owners/6/pets/7/visits/new";

fn pet_form(path: &str, name: &str, kind: &str, date: &str) -> RequestBuilder {
    post(path).form_fields([("name", name), ("type", kind), ("birthDate", date)])
}

fn fresh_session_location(result: MvcResult, target: &str) {
    let headers = result.response().headers();
    let location = headers.get_first("Location").expect("redirect location");
    let (path, id) = location
        .split_once(";jsessionid=")
        .expect("URL-rewritten session");
    assert_eq!(path, target);
    assert!(!id.is_empty());
    let cookie = headers.get_first("Set-Cookie").expect("session cookie");
    assert_eq!(
        cookie.split(';').next(),
        Some(format!("JSESSIONID={id}").as_str())
    );
}

// A preexisting search_path may point anywhere. Use a second schema owned by this test so
// reproducing either failure never writes to public or to another test's fixtures.
async fn alternate_search_path() -> (DataSource, JdbcTemplate, String, url::Url) {
    let mut base = url::Url::parse(&database_url()).unwrap();
    let admin = DataSource::connect(base.as_str()).await.unwrap();
    let jdbc = JdbcTemplate::new(admin.clone());
    let alternate = create_isolated_schema(&jdbc).await;
    base.query_pairs_mut()
        .append_pair("options", &format!("-c search_path={alternate}"))
        .append_pair("options[statement_timeout]", "10s");
    (admin, jdbc, alternate, base)
}

async fn owners_table_exists(admin: &DataSource, schema: &str) -> bool {
    sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(format!("{schema}.owners"))
        .fetch_one(admin.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn existing_postgres_options_and_url_fragment_do_not_redirect_fixture_or_requests() {
    let (admin, jdbc, alternate, mut base) = alternate_search_path().await;
    base.set_fragment(Some("test?fragment"));
    let result = with_clinic_at(base.as_str(), |mvc| async move {
        perform(&mvc, get("/owners/1"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("George Franklin"));
        perform(
            &mvc,
            owner_form("/owners/new", "123 Caramel Street", "London", "1316761638"),
        )
        .await
        .and_expect(status().is_class(3));
        perform(&mvc, get("/owners/11"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("Joe Bloggs"));
    })
    .await;
    let seeded_alternate = owners_table_exists(&admin, &alternate).await;
    drop_isolated_schema(&jdbc, &alternate).await;
    admin.pool().close().await;
    assert!(
        !seeded_alternate,
        "PetClinic seeded the preexisting search_path"
    );
    result.unwrap();
}

#[tokio::test]
async fn seed_is_rejected_when_current_schema_does_not_match() {
    let (admin, jdbc, alternate, base) = alternate_search_path().await;
    let expected = create_isolated_schema(&jdbc).await;
    let result = run_clinic(base.as_str(), &expected, |_| async {}).await;
    let seeded_alternate = owners_table_exists(&admin, &alternate).await;
    drop_isolated_schema(&jdbc, &expected).await;
    drop_isolated_schema(&jdbc, &alternate).await;
    admin.pool().close().await;
    assert!(
        !seeded_alternate,
        "PetClinic seeded before verifying current_schema()"
    );
    let error = result.unwrap_err().to_string();
    assert!(error.contains("current_schema()"), "{error}");
    assert!(error.contains(&expected), "{error}");
    assert!(error.contains(&alternate), "{error}");
}

#[tokio::test]
async fn owner_controller_tests__init_creation_form() {
    with_clinic(|mvc| async move {
        perform(&mvc, get("/owners/new"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("id=\"add-owner-form\""))
            .and_expect(content().contains("name=\"telephone\""));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_creation_form_success() {
    with_clinic(|mvc| async move {
        let created = perform(
            &mvc,
            owner_form("/owners/new", "123 Caramel Street", "London", "1316761638"),
        )
        .await
        .and_expect(status().is_class(3));
        fresh_session_location(created, "/owners/11");
        perform(&mvc, get("/owners/11"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("Joe Bloggs"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_creation_form_has_errors() {
    with_clinic(|mvc| async move {
        perform(
            &mvc,
            post("/owners/new").form_fields([
                ("firstName", "Joe"),
                ("lastName", "Bloggs"),
                ("city", "London"),
            ]),
        )
        .await
        .and_expect(status().is_ok())
        .and_expect(content().contains("id=\"add-owner-form\""))
        .and_expect(content().string_matching(
            "two field errors for missing address and telephone",
            |html| html.matches("must not be blank").count() == 2,
        ));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_creation_form_rejects_city_longer_than_column() {
    with_clinic(|mvc| async move {
        perform(
            &mvc,
            owner_form(
                "/owners/new",
                "123 Caramel Street",
                &"C".repeat(81),
                "1316761638",
            ),
        )
        .await
        .and_expect(status().is_ok())
        .and_expect(content().contains("id=\"add-owner-form\""))
        .and_expect(content().contains("size must be between 0 and 80"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_creation_form_rejects_address_longer_than_column() {
    with_clinic(|mvc| async move {
        perform(
            &mvc,
            owner_form("/owners/new", &"A".repeat(256), "London", "1316761638"),
        )
        .await
        .and_expect(status().is_ok())
        .and_expect(content().contains("id=\"add-owner-form\""))
        .and_expect(content().contains("size must be between 0 and 255"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__init_find_form() {
    with_clinic(|mvc| async move {
        perform(&mvc, get("/owners/find"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("id=\"search-owner-form\""))
            .and_expect(content().contains("name=\"lastName\""));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_find_form_success() {
    with_clinic(|mvc| async move {
        perform(&mvc, get("/owners?page=1"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("id=\"owners\""))
            .and_expect(content().contains("George Franklin"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_find_form_redirects_out_of_bounds_page_to_first_page() {
    with_clinic(|mvc| async move {
        for page in ["0", "2"] {
            perform(
                &mvc,
                get("/owners").query_params([("page", page), ("lastName", "Franklin")]),
            )
            .await
            .and_expect(status().is_class(3))
            .and_expect(redirected_url("/owners?page=1&lastName=Franklin"));
        }
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_find_form_by_last_name() {
    with_clinic(|mvc| async move {
        perform(
            &mvc,
            get("/owners?page=1").query_param("lastName", "Franklin"),
        )
        .await
        .and_expect(status().is_class(3))
        .and_expect(redirected_url("/owners/1"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_find_form_ignores_surrounding_whitespace() {
    with_clinic(|mvc| async move {
        for surname in [" Franklin", "Franklin ", " Franklin "] {
            perform(&mvc, get("/owners?page=1").query_param("lastName", surname))
                .await
                .and_expect(status().is_class(3))
                .and_expect(redirected_url("/owners/1"));
        }
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_find_form_with_whitespace_only_last_name_returns_all_owners()
 {
    with_clinic(|mvc| async move {
        perform(&mvc, get("/owners?page=1").query_param("lastName", "   "))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("id=\"owners\""))
            .and_expect(content().contains("George Franklin"))
            .and_expect(content().contains("Betty Davis"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_find_form_no_owners_found() {
    with_clinic(|mvc| async move {
        perform(
            &mvc,
            get("/owners?page=1").query_param("lastName", "Unknown Surname"),
        )
        .await
        .and_expect(status().is_ok())
        .and_expect(content().contains("id=\"search-owner-form\""))
        .and_expect(content().contains("<p>has not been found</p>"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__init_update_owner_form() {
    with_clinic(|mvc| async move {
        let result = perform(&mvc, get("/owners/1/edit"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("id=\"add-owner-form\""));
        for value in [
            "George",
            "Franklin",
            "110 W. Liberty St.",
            "Madison",
            "6085551023",
        ] {
            assert!(
                result
                    .response()
                    .body_text()
                    .contains(&format!("value=\"{value}\"")),
                "missing input value {value}"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_update_owner_form_success() {
    with_clinic(|mvc| async move {
        let result = perform(
            &mvc,
            owner_form(
                "/owners/1/edit",
                "123 Caramel Street",
                "London",
                "1616291589",
            ),
        )
        .await
        .and_expect(status().is_class(3));
        fresh_session_location(result, "/owners/1");
        perform(&mvc, get("/owners/1"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("Joe Bloggs"))
            .and_expect(content().contains("1616291589"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__process_update_owner_form_has_errors() {
    with_clinic(|mvc| async move {
        perform(&mvc, owner_form("/owners/1/edit", "", "London", ""))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("id=\"add-owner-form\""))
            .and_expect(
                content()
                    .string_matching("two field errors for blank address and telephone", |html| {
                        html.matches("must not be blank").count() == 2
                    }),
            );
        perform(&mvc, get("/owners/1"))
            .await
            .and_expect(content().contains("George Franklin"));
    })
    .await;
}

#[tokio::test]
async fn owner_controller_tests__show_owner() {
    with_clinic(|mvc| async move {
        let result = perform(&mvc, get("/owners/6"))
            .await
            .and_expect(status().is_ok());
        for fragment in [
            "Jean Coleman",
            "105 N. Lake St.",
            "Monona",
            "6085552654",
            "Samantha",
            "rabies shot",
        ] {
            assert!(
                result.response().body_text().contains(fragment),
                "missing owner detail: {fragment}"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn pet_controller_tests__init_creation_form() {
    with_clinic(|mvc| async move {
        perform(&mvc, get(PET_NEW))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains(">Add New Pet</button>"))
            .and_expect(content().contains("name=\"birthDate\""));
    })
    .await;
}

#[tokio::test]
async fn pet_controller_tests__process_creation_form_success() {
    with_clinic(|mvc| async move {
        let result = perform(&mvc, pet_form(PET_NEW, "Betty", "hamster", "2015-02-12"))
            .await
            .and_expect(status().is_class(3));
        fresh_session_location(result, "/owners/1");
        perform(&mvc, get("/owners/1"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("<dd>Betty</dd>"))
            .and_expect(content().contains("<dd>hamster</dd>"));
    })
    .await;
}

#[tokio::test]
async fn pet_controller_tests__process_creation_form_has_errors__process_creation_form_with_duplicate_name()
 {
    with_clinic(|mvc| async move {
        perform(&mvc, pet_form(PET_NEW, "Leo", "cat", "2015-02-12"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains(">Add New Pet</button>"))
            .and_expect(content().contains("is already in use"));
    })
    .await;
}

#[tokio::test]
async fn pet_controller_tests__process_creation_form_has_errors__init_update_form() {
    with_clinic(|mvc| async move {
        perform(&mvc, get(PET_EDIT))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains(">Edit Pet</button>"))
            .and_expect(content().contains("value=\"Leo\""));
    })
    .await;
}

#[tokio::test]
async fn visit_controller_tests__init_new_visit_form() {
    with_clinic(|mvc| async move {
        perform(&mvc, get(VISIT))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("Samantha"))
            .and_expect(content().contains("name=\"description\""));
    })
    .await;
}

#[tokio::test]
async fn visit_controller_tests__process_new_visit_form_success() {
    with_clinic(|mvc| async move {
        let tomorrow = (chrono::Local::now().date_naive() + chrono::Days::new(1)).to_string();
        let result = perform(
            &mvc,
            post(VISIT).form_fields([
                ("name", "George"),
                ("date", tomorrow.as_str()),
                ("description", "Visit Description"),
            ]),
        )
        .await
        .and_expect(status().is_class(3));
        fresh_session_location(result, "/owners/6");
        perform(&mvc, get("/owners/6"))
            .await
            .and_expect(content().contains("<td>Visit Description</td>"))
            .and_expect(content().contains(format!("<td>{tomorrow}</td>")));
    })
    .await;
}

#[tokio::test]
async fn visit_controller_tests__process_new_visit_form_has_errors_when_visit_date_is_not_in_future()
 {
    with_clinic(|mvc| async move {
        let today = chrono::Local::now().date_naive().to_string();
        perform(
            &mvc,
            post(VISIT).form_fields([
                ("name", "George"),
                ("date", today.as_str()),
                ("description", "Visit Description"),
            ]),
        )
        .await
        .and_expect(status().is_ok())
        .and_expect(content().contains("name=\"description\""))
        .and_expect(content().contains("Visit date must be in the future"));
    })
    .await;
}

#[tokio::test]
async fn vet_controller_tests__show_vet_list_html() {
    with_clinic(|mvc| async move {
        perform(&mvc, get("/vets.html?page=1"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("<td>James Carter</td>"));
    })
    .await;
}

#[tokio::test]
async fn vet_controller_tests__show_vet_list_redirects_out_of_bounds_page_to_first_page() {
    with_clinic(|mvc| async move {
        // The real seed has six vets (two pages); page 3 replaces the single-page mock's page 2.
        for page in ["0", "3"] {
            perform(&mvc, get("/vets.html").query_param("page", page))
                .await
                .and_expect(status().is_class(3))
                .and_expect(redirected_url("/vets.html?page=1"));
        }
    })
    .await;
}

#[tokio::test]
async fn vet_controller_tests__show_resources_vet_list() {
    with_clinic(|mvc| async move {
        perform(&mvc, get("/vets").accept(&["application/json"]))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().content_type("application/json"))
            .and_expect(json_path("$.vetList[0].id", eq(1)));
    })
    .await;
}

#[tokio::test]
async fn welcome_controller_tests__welcome() {
    with_clinic(|mvc| async move {
        perform(&mvc, get("/"))
            .await
            .and_expect(status().is_ok())
            .and_expect(content().contains("<h2>Welcome</h2>"));
    })
    .await;
}
