mod common;
use ultrafast_orm::jdbc::{DataAccessError, JdbcTemplate, Row, SqlValue};
use ultrafast_orm::{
    ContextEntity, ContextError, Entity, EntityMapping, MappedEntity, PersistenceContext,
};

#[derive(Debug)]
struct Item {
    id: Option<i32>,
    name: String,
    version: i32,
}
impl Entity for Item {
    const MAPPING: EntityMapping = EntityMapping {
        table: "uf_jpa_pc_items",
        columns: &["id", "name", "version"],
        id: "id",
        generated: false,
    };
    fn from_row(row: &Row<'_>) -> Result<Self, DataAccessError> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            version: row.get(2)?,
        })
    }
    fn values(&self) -> Vec<SqlValue> {
        vec![
            self.id.into(),
            self.name.clone().into(),
            self.version.into(),
        ]
    }
}
impl MappedEntity for Item {
    type Id = i32;
    fn key(&self) -> Option<i32> {
        self.id
    }
    fn set_id(&mut self, id: i32) {
        self.id = Some(id);
    }
}
impl ContextEntity for Item {
    const VERSION_COLUMN: Option<&'static str> = Some("version");
    fn assign_version(&mut self, value: &SqlValue) -> Result<(), DataAccessError> {
        let SqlValue::I32(value) = value else {
            return Err(DataAccessError::TypeMismatch("expected i32 version".into()));
        };
        self.version = *value;
        Ok(())
    }
}

#[tokio::test]
async fn identity_dirty_check_and_flush_order() -> Result<(), Box<dyn std::error::Error>> {
    let db = fixture().await?;
    let jdbc = &db.jdbc;
    let ds = jdbc.data_source();
    let (old, new) = PersistenceContext::<Item>::transaction(ds, |context| {
        Box::pin(async move {
            let original = context.find(1).await?.expect("seed row");
            let same = context.find(1).await?.expect("managed row");
            assert!(original.same_instance(&same));
            context.remove(2).await?;
            let inserted = context
                .persist(Item {
                    id: Some(3),
                    name: "insert".into(),
                    version: 0,
                })
                .await?;
            original.mutate(|item| item.name = "dirty".into())?;
            assert_eq!(
                context
                    .find(1)
                    .await?
                    .unwrap()
                    .read(|item| item.name.clone())?,
                "dirty"
            );
            assert!(context.find(2).await?.is_none());
            context.flush().await?;
            assert_eq!(original.read(|item| item.version)?, 1);
            assert_eq!(inserted.read(|item| item.version)?, 0);
            Ok((original, inserted))
        })
    })
    .await?;
    let rows = jdbc
        .query_for_list::<String>("SELECT kind FROM uf_jpa_pc_log ORDER BY sequence", &[])
        .await?;
    assert_eq!(
        rows,
        ["INSERT", "UPDATE", "DELETE"],
        "Hibernate groups actions in this order, rather than the order of caller operations"
    );
    assert_eq!(
        jdbc.query_for_value::<i32>("SELECT version FROM uf_jpa_pc_items WHERE id = 1", &[])
            .await?,
        1,
        "commit flush does not write the clean row twice"
    );
    let reloaded = PersistenceContext::<Item>::transaction(ds, |context| {
        Box::pin(async move { Ok(context.find(1).await?.unwrap()) })
    })
    .await?;
    assert!(!old.same_instance(&reloaded));
    assert!(!old.same_instance(&new));
    assert_eq!(reloaded.read(|item| item.name.clone())?, "dirty");
    db.close().await
}

#[tokio::test]
async fn stale_version_marks_whole_transaction_for_rollback()
-> Result<(), Box<dyn std::error::Error>> {
    let db = fixture().await?;
    let jdbc = &db.jdbc;
    let ds = jdbc.data_source();
    let inside = jdbc.clone();
    let result = PersistenceContext::<Item>::transaction(ds, move |context| {
        Box::pin(async move {
            let original = context.find(1).await?.expect("seed row");
            context
                .persist(Item {
                    id: Some(77),
                    name: "pending insert".into(),
                    version: 0,
                })
                .await?;
            inside
                .update("UPDATE uf_jpa_pc_items SET version = 5 WHERE id = 1", &[])
                .await?;
            original.mutate(|item| item.name = "stale write".into())?;
            assert!(matches!(
                context.flush().await,
                Err(ContextError::OptimisticLock { .. })
            ));
            Ok(()) // Cannot commit even if the application catches the flush error.
        })
    })
    .await;
    assert!(
        matches!(result, Err(ContextError::RollbackOnly)),
        "{result:?}"
    );
    let rows = jdbc
        .query_for_list::<String>("SELECT name FROM uf_jpa_pc_items ORDER BY id", &[])
        .await?;
    assert_eq!(rows, ["original", "remove"]);
    assert_eq!(
        jdbc.query_for_value::<i32>("SELECT version FROM uf_jpa_pc_items WHERE id = 1", &[])
            .await?,
        0
    );
    db.close().await
}

struct Fixture {
    jdbc: JdbcTemplate,
    mysql: bool,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Fixture {
    async fn close(self) -> Result<(), Box<dyn std::error::Error>> {
        if self.mysql {
            self.jdbc
                .execute("DROP TABLE uf_jpa_pc_items, uf_jpa_pc_log")
                .await?;
        }
        Ok(())
    }
}

async fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    // MySQL triggers require real tables. Only the two tests in this binary share these
    // test-only table names, and Database CI supplies a dedicated server and database.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let serial = SERIAL.lock().await;
    let (jdbc, dialect) = common::open().await?;
    if dialect.is_mysql() {
        for sql in [
            "CREATE TABLE uf_jpa_pc_items (id INT PRIMARY KEY, name TEXT NOT NULL, version INT NOT NULL) ENGINE=InnoDB",
            "INSERT INTO uf_jpa_pc_items VALUES (1, 'original', 0), (2, 'remove', 0)",
            "CREATE TABLE uf_jpa_pc_log (sequence BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY, kind TEXT NOT NULL) ENGINE=InnoDB",
            "CREATE TRIGGER uf_jpa_pc_insert AFTER INSERT ON uf_jpa_pc_items FOR EACH ROW INSERT INTO uf_jpa_pc_log (kind) VALUES ('INSERT')",
            "CREATE TRIGGER uf_jpa_pc_update AFTER UPDATE ON uf_jpa_pc_items FOR EACH ROW INSERT INTO uf_jpa_pc_log (kind) VALUES ('UPDATE')",
            "CREATE TRIGGER uf_jpa_pc_delete AFTER DELETE ON uf_jpa_pc_items FOR EACH ROW INSERT INTO uf_jpa_pc_log (kind) VALUES ('DELETE')",
        ] {
            jdbc.execute(sql).await?;
        }
    } else {
        jdbc.execute("CREATE TEMP TABLE uf_jpa_pc_items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, version INTEGER NOT NULL);
            INSERT INTO uf_jpa_pc_items VALUES (1, 'original', 0), (2, 'remove', 0);
            CREATE TEMP TABLE uf_jpa_pc_log (sequence BIGINT GENERATED ALWAYS AS IDENTITY, kind TEXT NOT NULL);
            CREATE FUNCTION pg_temp.uf_jpa_pc_audit() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN INSERT INTO uf_jpa_pc_log (kind) VALUES (TG_OP); RETURN NULL; END; $$;
            CREATE TRIGGER uf_jpa_pc_audit AFTER INSERT OR UPDATE OR DELETE ON uf_jpa_pc_items
            FOR EACH ROW EXECUTE FUNCTION pg_temp.uf_jpa_pc_audit();").await?;
    }
    Ok(Fixture {
        jdbc,
        mysql: dialect.is_mysql(),
        _serial: serial,
    })
}
