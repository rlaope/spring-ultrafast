#![cfg(feature = "db-integration")]

use std::sync::Arc;
use ultrafast_jdbc::DatabaseUrl;
use ultrafast_jdbc::mysql::MySqlDataSource;
use ultrafast_r2dbc::mysql::MySqlConnectionFactory;
use ultrafast_r2dbc::{DataAccessError, DatabaseClient, Parameter, R2dbcTransactionManager};
use ultrafast_tx::{Isolation, TransactionDefinition, TransactionTemplate, TxError};

#[tokio::test]
async fn mysql_family_client_binds_and_rolls_back() {
    let url: DatabaseUrl = std::env::var("DB_MATRIX_MYSQL_URL")
        .expect("Set DB_MATRIX_MYSQL_URL")
        .parse()
        .unwrap();
    let source = MySqlDataSource::connect(&url, None, None, 2).await.unwrap();
    let factory = Arc::new(MySqlConnectionFactory::from_data_source(source.clone()));
    let db = DatabaseClient::create(factory.clone()).unwrap();
    let tm = Arc::new(R2dbcTransactionManager::new(factory));
    let table = format!("r2dbc_matrix_{}", std::process::id());
    source.update(&format!("CREATE TABLE {table} (id INT PRIMARY KEY, label VARCHAR(50) NOT NULL) ENGINE=InnoDB"), &[]).await.unwrap();
    let insert = format!("INSERT INTO {table} VALUES (:id, :text)");
    let select = format!("SELECT label FROM {table} WHERE id IN (:ids) OR id = :again ORDER BY id");
    let tx = TransactionTemplate::with_definition(
        tm,
        TransactionDefinition {
            isolation: Isolation::ReadCommitted,
            ..TransactionDefinition::with_defaults()
        },
    );
    let result: Result<(), TxError<DataAccessError>> = tx
        .execute(|status| async move {
            let written = db
                .sql(&insert)
                .bind_name("id", 1_i32)
                .bind_name("text", "literal: '?\\猫")
                .fetch()
                .rows_updated()
                .await?;
            assert_eq!(written, 1);
            let rows = db
                .sql(&select)
                .bind_name_parameter("ids", Parameter::list([1_i32, 2]))
                .bind_name("again", 1_i32)
                .map(|row| row.get::<String>("label"))
                .all()
                .await?;
            assert_eq!(rows, vec!["literal: '?\\猫"]);
            status.set_rollback_only();
            Ok(())
        })
        .await;
    let rows = source
        .query(&format!("SELECT COUNT(*) FROM {table}"), &[], |row| {
            let value = ultrafast_jdbc::mysql::mysql_value(row, 0)?;
            <i64 as ultrafast_jdbc::FromSql>::from_sql(value)
        })
        .await;
    source
        .update(&format!("DROP TABLE {table}"), &[])
        .await
        .unwrap();
    result.unwrap();
    assert_eq!(rows.unwrap(), vec![0]);
}
