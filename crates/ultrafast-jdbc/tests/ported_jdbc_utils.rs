use ultrafast_jdbc::{DatabaseDriver, driver::common_database_name};

#[test]
fn common_database_name_preserves_mysql_and_mariadb() {
    // JdbcUtilsTests#commonDatabaseName (Spring Framework 7.0.11).
    for (source, expected) in [
        ("Oracle", "Oracle"),
        ("DB2-for-Spring", "DB2"),
        ("Sybase SQL Server", "Sybase"),
        ("Adaptive Server Enterprise", "Sybase"),
        ("MySQL", "MySQL"),
        ("MariaDB", "MariaDB"),
    ] {
        assert_eq!(common_database_name(Some(source)), Some(expected));
    }
    assert_eq!(common_database_name(None), None);
    assert_eq!(
        DatabaseDriver::from_product_name("MySQL"),
        Some(DatabaseDriver::MySql)
    );
    assert_eq!(
        DatabaseDriver::from_product_name("MariaDB"),
        Some(DatabaseDriver::MariaDb)
    );
}
