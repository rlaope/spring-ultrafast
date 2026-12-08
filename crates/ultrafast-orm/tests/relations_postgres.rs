use sqlx::postgres::PgPoolOptions;
use ultrafast_orm::jdbc::{DEFAULT_URL, DataSource, JdbcTemplate};
use ultrafast_orm::{Repository, entity};

#[entity(table = "uf_orm_parent")]
struct Parent {
    #[id]
    id: i32,
    #[one_to_many(mapped_by = parent_id, order_by = label)]
    children: Vec<Child>,
}

#[entity(table = "uf_orm_child")]
struct Child {
    #[id]
    id: i32,
    parent_id: Option<i32>,
    label: String,
    #[many_to_one(foreign_key = parent_id)]
    parent: Option<Parent>,
}

#[tokio::test]
async fn explicit_relationships_use_foreign_key_and_order() -> Result<(), Box<dyn std::error::Error>>
{
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.into());
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;
    for sql in [
        "CREATE TEMP TABLE uf_orm_parent (id INT PRIMARY KEY)",
        "CREATE TEMP TABLE uf_orm_child (id INT PRIMARY KEY, parent_id INT, label TEXT NOT NULL)",
        "INSERT INTO uf_orm_parent VALUES (1), (2)",
        "INSERT INTO uf_orm_child VALUES (1, 1, 'Zulu'), (2, 1, 'Alpha'), (3, 2, 'Other'), (4, NULL, 'Detached')",
    ] {
        sqlx::query(sql).execute(&pool).await?;
    }
    let jdbc = JdbcTemplate::new(DataSource::from_pool(pool));
    let parents = Repository::<Parent>::new(jdbc.clone())?;
    let children = Repository::<Child>::new(jdbc)?;
    let mut parent = parents.find_by_id(1).await?.unwrap();
    assert!(parent.children.is_empty());
    parent.fetch_children(&children).await?;
    assert_eq!(
        parent
            .children
            .iter()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>(),
        ["Alpha", "Zulu"]
    );
    assert!(parent.children[0].parent.is_none());
    parent.children[0].fetch_parent(&parents).await?;
    assert_eq!(parent.children[0].parent.as_ref().map(|p| p.id), Some(1));
    assert_eq!(
        Parent::fetch_children_for(&children, &[1, 2]).await?.len(),
        3
    );
    assert!(Parent::fetch_children_for(&children, &[]).await?.is_empty());
    let mut detached = children.find_by_id(4).await?.unwrap();
    detached.fetch_parent(&parents).await?;
    assert!(detached.parent.is_none());
    Ok(())
}
