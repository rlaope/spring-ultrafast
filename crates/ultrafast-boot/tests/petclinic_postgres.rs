//! The real hand-ported PetClinic context and repositories, without its manual database beans.
#![cfg(feature = "jdbc")]

use bytes::Bytes;
use petclinic::{
    PetClinicApplication,
    config::{DATA_SQL, SCHEMA_SQL},
};
use ultrafast_boot::{
    BootEnvironment, Plan, SpringApplication,
    jdbc::{SqlResources, register},
};
use ultrafast_context::core::BoxError;
use ultrafast_jdbc::{DEFAULT_URL, DataSource, DataSourceTransactionManager, JdbcTemplate};
use ultrafast_tx::{PlatformTransactionManager, with_transaction_manager};
use ultrafast_webmvc::{
    Request, build_dispatcher,
    web::{HttpHeaders, HttpMethod},
};

#[tokio::test]
async fn petclinic_without_its_handwritten_infrastructure() -> Result<(), BoxError> {
    let admin_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let admin = DataSource::connect(&admin_url).await?;
    let mut nonce = [0; 8];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let database = format!("uf_boot_{:016x}", u64::from_ne_bytes(nonce));
    let mut url = url::Url::parse(&admin_url)?;
    url.set_path(&format!("/{database}"));
    let admin_jdbc = JdbcTemplate::new(admin.clone());
    admin_jdbc
        .execute(&format!("CREATE DATABASE {database}"))
        .await?;
    let observed = launch(&url, &database).await;
    let dropped = admin_jdbc
        .execute(&format!("DROP DATABASE {database} WITH (FORCE)"))
        .await;
    admin.pool().close().await;
    let (count, status, has_vet) = observed?;
    dropped?;
    assert_eq!((count, status, has_vet), (6, 200, true));
    Ok(())
}

async fn launch(url: &url::Url, database: &str) -> Result<(i64, u16, bool), BoxError> {
    let resources = SqlResources::new()
        .packaged("db/postgres/schema.sql", SCHEMA_SQL)
        .packaged("db/postgres/data.sql", DATA_SQL);
    let plan = register(Plan::new(), resources);
    let environment = BootEnvironment::new().without_system_environment().args([
        format!("--spring.datasource.url={url}"),
        "--spring.datasource.hikari.maximum-pool-size=3".into(),
        "--spring.sql.init.mode=always".into(),
        "--spring.sql.init.platform=postgres".into(),
        "--spring.sql.init.schema-locations=classpath:db/postgres/schema.sql".into(),
        "--spring.sql.init.data-locations=classpath:db/postgres/data.sql".into(),
        "--spring.main.web-application-type=none".into(),
        "--spring.main.banner-mode=off".into(),
    ]);
    let ctx = SpringApplication::new(plan)
        .environment(environment)
        .application::<PetClinicApplication>()
        .configure(|builder| {
            Ok(builder
                .exclude("petclinic::config::DataConfig")
                .exclude("petclinic::config::SqlInitializer"))
        })
        .run()
        .await?;
    let data_source = ctx.get_bean_named::<DataSource>("dataSource")?;
    let template = ctx.get_bean_named::<JdbcTemplate>("jdbcTemplate")?;
    let manager = ctx.get_bean_named::<DataSourceTransactionManager>("transactionManager")?;
    assert_eq!(
        data_source.resource_key(),
        manager.data_source().resource_key()
    );
    assert_eq!(
        data_source.resource_key(),
        template.data_source().resource_key()
    );
    assert_eq!(data_source.pool().options().get_max_connections(), 3);
    let actual: String = sqlx::query_scalar("select current_database()::text")
        .fetch_one(data_source.pool())
        .await?;
    assert_eq!(actual, database);
    let count = template
        .query_for_value::<i64>("SELECT COUNT(*) FROM vets", &[])
        .await?;
    let dispatcher = build_dispatcher(&ctx, &ctx.get_environment())?;
    let tx = ctx.get_bean_named::<dyn PlatformTransactionManager>("transactionManager")?;
    let req = Request::new(HttpMethod::GET, "/vets", HttpHeaders::new(), Bytes::new());
    let response = with_transaction_manager(tx, dispatcher.dispatch(req)).await;
    let has_vet = String::from_utf8_lossy(response.body()).contains("James");
    let status = response.status().value();
    ctx.close_async().await;
    data_source.pool().close().await;
    Ok((count, status, has_vet))
}
