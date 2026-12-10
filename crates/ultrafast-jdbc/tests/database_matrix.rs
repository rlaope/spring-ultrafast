#![cfg(feature = "db-integration")]

// Driver-level SQL probes. The ORM and JPA crates separately exercise their repositories.
extern crate self as ultrafast_orm;
pub use ultrafast_jdbc as jdbc;
#[path = "../../ultrafast-orm/src/dialect/mod.rs"]
pub mod dialect;
#[allow(dead_code)] // Production JPQL also uses the deferred marker API.
#[path = "../../ultrafast-data-jpa/src/dialect/mod.rs"]
mod jpa_dialect;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use jdbc::mysql::{MySqlDataSource, mysql_value};
use jdbc::{
    DataAccessError, DataSource, DatabaseDriver, DatabaseUrl, FromSql, JdbcTemplate, SqlValue,
};
use jpa_dialect::Binds;

fn target(key: &str) -> DatabaseUrl {
    std::env::var(key)
        .unwrap_or_else(|_| panic!("Set {key} for this service-backed test"))
        .parse()
        .expect("test JDBC URL")
}

#[tokio::test]
async fn mysql_family_executes_dialect_statements() {
    let url = target("DB_MATRIX_MYSQL_URL");
    let source = MySqlDataSource::connect(&url, None, None, 1).await.unwrap();
    let version = source
        .query("SELECT VERSION()", &[], |row| {
            String::from_sql(mysql_value(row, 0)?)
        })
        .await
        .unwrap();
    match source.driver() {
        DatabaseDriver::MySql => assert!(version[0].starts_with("8."), "{}", version[0]),
        DatabaseDriver::MariaDb => assert!(version[0].contains("MariaDB"), "{}", version[0]),
        _ => panic!("expected MySQL 8 or MariaDB"),
    }
    println!("server version: {}", version[0]);
    let d = dialect::Dialect(source.driver());
    let ident = d.identifier("rank`label");
    let ddl = format!(
        "CREATE TEMPORARY TABLE db_lane (id {}, {ident} VARCHAR(30) UNIQUE NOT NULL, active BOOLEAN NOT NULL, happened {}, local_time {}, born DATE, payload VARBINARY(32))",
        d.identity(),
        d.instant(),
        d.local_timestamp()
    );
    source.update(&ddl, &[]).await.unwrap();
    let now = DateTime::parse_from_rfc3339("2026-01-03T12:42:07.123456Z")
        .unwrap()
        .with_timezone(&Utc);
    let today = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
    let insert = format!(
        "INSERT INTO db_lane ({ident}, active, happened, local_time, born, payload) VALUES (?, {}, ?, ?, ?, ?)",
        d.boolean(true)
    );
    let payload = SqlValue::Bytes(vec![0, 255, 2]);
    let args = |name: &str| {
        [
            name.into(),
            now.into(),
            now.naive_utc().into(),
            today.into(),
            payload.clone(),
        ]
    };
    assert!(d.identity_returning("id").is_none());
    assert_eq!(
        source.update(&insert, &args("O'Neil\\?é")).await.unwrap(),
        (1, Some(1))
    );
    assert_eq!(
        source.update(&insert, &args("Harris")).await.unwrap(),
        (1, Some(2))
    );
    let duplicate = source.update(&insert, &args("Harris")).await.unwrap_err();
    assert!(
        matches!(duplicate, DataAccessError::DuplicateKey(_)),
        "{duplicate:?}"
    );
    let mut binds = Binds::new(d);
    let sql = format!(
        "SELECT id, {ident}, active, happened, local_time, born, payload FROM db_lane WHERE id >= {} AND (id <= {} OR id = {}) ORDER BY id{}",
        binds.marker(1),
        binds.marker(0),
        binds.marker(0),
        d.page(1, 1)
    );
    let bound = binds.values(&[2_i64.into(), 1_i64.into()]).unwrap();
    assert_eq!(bound, vec![1_i64.into(), 2_i64.into(), 2_i64.into()]);
    let page = source
        .query(&sql, &bound, |row| {
            Ok((
                i64::from_sql(mysql_value(row, 0)?)?,
                String::from_sql(mysql_value(row, 1)?)?,
                bool::from_sql(mysql_value(row, 2)?)?,
                DateTime::<Utc>::from_sql(mysql_value(row, 3)?)?,
                NaiveDateTime::from_sql(mysql_value(row, 4)?)?,
                NaiveDate::from_sql(mysql_value(row, 5)?)?,
                mysql_value(row, 6)?,
            ))
        })
        .await
        .unwrap();
    assert_eq!(
        page,
        vec![(
            2,
            "Harris".into(),
            true,
            now,
            now.naive_utc(),
            today,
            payload
        )]
    );
    assert!(binds.values(&[SqlValue::Null]).is_err());
    source.pool().close().await;
}

#[tokio::test]
async fn mysql_binary_collation_allows_typed_text_without_altering_binary_columns() {
    let url = target("DB_MATRIX_MYSQL_URL");
    let source = MySqlDataSource::connect(&url, None, None, 1).await.unwrap();
    let jdbc = JdbcTemplate::new(DataSource::from_mysql(source));
    jdbc.execute("CREATE TEMPORARY TABLE uf_binary_collation (name VARCHAR(30) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin, note VARCHAR(30) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin, bin VARBINARY(16))").await.unwrap();
    let name = "Zażółć 🐾";
    let payload = vec![0, 255, 2];
    jdbc.update(
        "INSERT INTO uf_binary_collation VALUES (?, NULL, ?)",
        &[name.into(), payload.clone().into()],
    )
    .await
    .unwrap();
    let actual = jdbc
        .query(
            "SELECT name, note, bin FROM uf_binary_collation",
            &|row: &jdbc::Row<'_>, _| {
                let binary: Vec<u8> = row.get(2)?;
                assert_eq!(row.value(2)?, SqlValue::Bytes(binary.clone()));
                assert!(matches!(
                    row.get::<String>(2),
                    Err(DataAccessError::TypeMismatch(_))
                ));
                Ok((
                    row.get::<String>(0)?,
                    row.get_by_name::<Option<String>>("NAME")?,
                    row.get::<Option<String>>(1)?,
                    binary,
                ))
            },
            &[],
        )
        .await
        .unwrap();
    assert_eq!(
        actual,
        [(name.to_owned(), Some(name.to_owned()), None, payload)]
    );
}

#[tokio::test]
async fn postgres_executes_dialect_statements() {
    let url = std::env::var("DB_MATRIX_POSTGRES_URL").expect("Set DB_MATRIX_POSTGRES_URL");
    let ds = DataSource::connect(&url).await.unwrap();
    let jdbc = JdbcTemplate::new(ds);
    let d = dialect::Dialect(DatabaseDriver::PostgreSql);
    let ident = d.identifier("rank\"label");
    let pk = d.identity_returning("id").unwrap();
    // A regular table is avoided: keep the test's schema and all statements on a
    // single explicitly leased connection, with no public schema mutations.
    let mut conn = jdbc.data_source().pool().acquire().await.unwrap();
    let ddl = format!(
        "CREATE TEMPORARY TABLE db_lane (id {}, {ident} VARCHAR(30), active BOOLEAN NOT NULL, happened {} NOT NULL)",
        d.identity(),
        d.instant()
    );
    sqlx::query(&ddl).execute(&mut *conn).await.unwrap();
    let mut insert_binds = Binds::new(d);
    let marker = insert_binds.marker(0);
    let sql = format!(
        "INSERT INTO db_lane ({ident}, active, happened) VALUES ({marker}, {}, CURRENT_TIMESTAMP){pk}",
        d.boolean(true)
    );
    let id: i64 = sqlx::query_scalar(&sql)
        .bind("O'Neil\\?é")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(id, 1);
    let mut binds = Binds::new(d);
    let sql = format!(
        "SELECT {ident}, active FROM db_lane WHERE id = {} OR id = {} ORDER BY id{}",
        binds.marker(0),
        binds.marker(0),
        d.page(1, 0)
    );
    let args = binds.values(&[id.into()]).unwrap();
    let row: (String, bool) = sqlx::query_as(&sql)
        .bind(args[0].clone())
        .bind(args[1].clone())
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(row, ("O'Neil\\?é".into(), true));
    conn.close().await.unwrap();
}
