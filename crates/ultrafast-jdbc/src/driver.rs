//! Database selection for JDBC URLs. Parsing does not connect to a server.

use std::{fmt, str::FromStr};

use ultrafast_tx::DataAccessError;

/// The database whose SQL semantics apply (H2 is emulated on SQLite).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatabaseDriver {
    PostgreSql,
    MySql,
    MariaDb,
    H2,
}

impl DatabaseDriver {
    /// The corresponding Spring Boot driver class identifier, not a loaded JVM class.
    pub fn jdbc_class_name(self) -> &'static str {
        match self {
            Self::PostgreSql => "org.postgresql.Driver",
            Self::MySql => "com.mysql.cj.jdbc.Driver",
            Self::MariaDb => "org.mariadb.jdbc.Driver",
            Self::H2 => "org.h2.Driver",
        }
    }

    /// Look up the native database adapter for a JDBC metadata product name.
    pub fn from_product_name(name: &str) -> Option<Self> {
        let name = common_database_name(Some(name))?;
        if name.eq_ignore_ascii_case("MySQL") {
            Some(Self::MySql)
        } else if name.eq_ignore_ascii_case("MariaDB") {
            Some(Self::MariaDb)
        } else if name.eq_ignore_ascii_case("PostgreSQL") {
            Some(Self::PostgreSql)
        } else if name.eq_ignore_ascii_case("H2") {
            Some(Self::H2)
        } else {
            None
        }
    }
}

/// Spring JDBC `JdbcUtils.commonDatabaseName`: normalize driver metadata aliases without
/// conflating MySQL with MariaDB (which share the SQLx wire driver).
pub fn common_database_name(source: Option<&str>) -> Option<&str> {
    let name = source?;
    Some(if name.starts_with("DB2") {
        "DB2"
    } else if matches!(
        name,
        "Sybase SQL Server" | "Adaptive Server Enterprise" | "ASE"
    ) || name.eq_ignore_ascii_case("sql server")
    {
        "Sybase"
    } else {
        name
    })
}

/// A normalized connection target. Debug output omits user info, database names and options.
#[derive(Clone, Eq, PartialEq)]
pub struct DatabaseUrl {
    driver: DatabaseDriver,
    target: String,
}

impl fmt::Debug for DatabaseUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatabaseUrl")
            .field("driver", &self.driver)
            .finish_non_exhaustive()
    }
}

fn invalid(message: &str) -> DataAccessError {
    DataAccessError::InvalidDataAccessResourceUsage(message.into())
}

/// Decode query keys like SQLx's form-urlencoded parser. Do not inspect the fragment (or
/// decode values here): pass the original URL to the driver for typed value validation.
fn option_keys(target: &str) -> impl Iterator<Item = Option<String>> + '_ {
    let target = target.split_once('#').map_or(target, |(base, _)| base);
    target
        .split_once('?')
        .map(|(_, query)| query)
        .into_iter()
        .flat_map(|query| query.split('&').filter(|pair| !pair.is_empty()))
        .map(|pair| {
            let (key, _) = pair.split_once('=')?;
            let mut input = key.bytes();
            let mut decoded = Vec::with_capacity(key.len());
            while let Some(byte) = input.next() {
                decoded.push(match byte {
                    b'+' => b' ',
                    b'%' => {
                        let upper = char::from(input.next()?).to_digit(16)? as u8;
                        let lower = char::from(input.next()?).to_digit(16)? as u8;
                        upper << 4 | lower
                    }
                    byte => byte,
                });
            }
            String::from_utf8(decoded).ok()
        })
}

impl FromStr for DatabaseUrl {
    type Err = DataAccessError;

    fn from_str(url: &str) -> Result<Self, Self::Err> {
        if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(invalid(
                "Invalid database URL: empty or contains whitespace",
            ));
        }
        let (jdbc, url) = match url.strip_prefix("jdbc:") {
            Some(rest) => (true, rest),
            None => (false, url),
        };
        let (protocol, rest) = url
            .split_once(':')
            .ok_or_else(|| invalid("Invalid database URL: missing protocol"))?;
        let driver = match protocol {
            "postgresql" => DatabaseDriver::PostgreSql,
            "postgres" if !jdbc => DatabaseDriver::PostgreSql,
            "mysql" => DatabaseDriver::MySql,
            "mariadb" => DatabaseDriver::MariaDb,
            "h2" if jdbc => DatabaseDriver::H2,
            _ => return Err(invalid("Unsupported database URL protocol")),
        };
        if driver == DatabaseDriver::H2 {
            let rest = rest
                .strip_prefix("mem:")
                .ok_or_else(|| invalid("Unsupported H2 URL: only jdbc:h2:mem: is supported"))?;
            let mut parts = rest.split(';');
            let name = parts.next().unwrap_or_default();
            if !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            {
                return Err(invalid("Unsupported H2 in-memory database name"));
            }
            let mut flags = [false; 4];
            for part in parts {
                let index = match part.to_ascii_uppercase().as_str() {
                    "DB_CLOSE_DELAY=-1" => 0,
                    "DB_CLOSE_ON_EXIT=FALSE" => 1,
                    "MODE=POSTGRESQL" => 2,
                    "DATABASE_TO_LOWER=TRUE" => 3,
                    _ => return Err(invalid("Unsupported H2 in-memory URL option")),
                };
                if std::mem::replace(&mut flags[index], true) {
                    return Err(invalid("Duplicate H2 in-memory URL option"));
                }
            }
            return Ok(Self {
                driver,
                target: name.into(),
            });
        }
        let scheme = match driver {
            DatabaseDriver::PostgreSql => "postgresql",
            _ => "mysql",
        };
        let target = if let Some(authority_and_path) = rest.strip_prefix("//") {
            if jdbc {
                let authority = authority_and_path
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or_default();
                if authority.is_empty()
                    || authority.contains(',')
                    || rest.contains('#')
                    || rest.contains('\\')
                {
                    return Err(invalid("Invalid or unsupported JDBC authority"));
                }
            }
            format!("{scheme}:{rest}")
        } else if jdbc
            && driver == DatabaseDriver::PostgreSql
            && !rest.is_empty()
            && !rest.contains(['/', '#', '\\'])
        {
            format!("{scheme}://localhost/{rest}")
        } else {
            return Err(invalid("Invalid database URL: expected //host/database"));
        };
        Ok(Self { driver, target })
    }
}

impl DatabaseUrl {
    pub fn driver(&self) -> DatabaseDriver {
        self.driver
    }

    /// The logical database name for `jdbc:h2:mem:`, if one was given.
    pub fn h2_name(&self) -> Option<&str> {
        (self.driver == DatabaseDriver::H2 && !self.target.is_empty()).then_some(&self.target)
    }

    /// MySQL and MariaDB share a wire driver; the logical driver is retained separately.
    pub fn mysql_options(&self) -> Result<sqlx::mysql::MySqlConnectOptions, DataAccessError> {
        if !matches!(self.driver, DatabaseDriver::MySql | DatabaseDriver::MariaDb) {
            return Err(invalid(
                "This DataSource API requires a MySQL or MariaDB URL",
            ));
        }
        for key in option_keys(&self.target) {
            let Some(key) = key else {
                return Err(invalid("Invalid MySQL connection URL option"));
            };
            if !matches!(
                key.as_str(),
                "ssl-mode"
                    | "sslmode"
                    | "ssl-ca"
                    | "sslca"
                    | "ssl-cert"
                    | "sslcert"
                    | "ssl-key"
                    | "sslkey"
                    | "charset"
                    | "collation"
                    | "socket"
                    | "statement-cache-capacity"
            ) {
                return Err(invalid("Unsupported MySQL connection URL option"));
            }
        }
        self.target
            .parse()
            .map_err(|_| invalid("Invalid MySQL connection URL"))
    }

    /// Convert to typed sqlx options for the existing PostgreSQL-only API.
    pub fn postgres_options(&self) -> Result<sqlx::postgres::PgConnectOptions, DataAccessError> {
        if self.driver != DatabaseDriver::PostgreSql {
            return Err(invalid("This DataSource API requires a PostgreSQL URL"));
        }
        for key in option_keys(&self.target) {
            let Some(key) = key else {
                return Err(invalid("Invalid PostgreSQL connection URL option"));
            };
            let key = key.as_str();
            if !(matches!(
                key,
                "sslmode"
                    | "ssl-mode"
                    | "sslrootcert"
                    | "ssl-root-cert"
                    | "ssl-ca"
                    | "sslcert"
                    | "ssl-cert"
                    | "sslkey"
                    | "ssl-key"
                    | "statement-cache-capacity"
                    | "host"
                    | "hostaddr"
                    | "port"
                    | "dbname"
                    | "user"
                    | "password"
                    | "application_name"
                    | "options"
            ) || key
                .strip_prefix("options[")
                .and_then(|key| key.strip_suffix(']'))
                .is_some_and(|key| !key.is_empty()))
            {
                return Err(invalid("Unsupported PostgreSQL connection URL option"));
            }
        }
        self.target
            .parse()
            .map_err(|_| invalid("Invalid PostgreSQL connection URL"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_jdbc_drivers_without_exposing_credentials() {
        for (text, driver) in [
            ("jdbc:postgresql://db:5432/pets", DatabaseDriver::PostgreSql),
            ("jdbc:postgresql:pets", DatabaseDriver::PostgreSql),
            (
                "jdbc:mysql://user:password@localhost:3306/pets",
                DatabaseDriver::MySql,
            ),
            ("jdbc:mariadb://[::1]/pets", DatabaseDriver::MariaDb),
            (
                "jdbc:h2:mem:pets;DB_CLOSE_DELAY=-1;DB_CLOSE_ON_EXIT=FALSE",
                DatabaseDriver::H2,
            ),
        ] {
            let url: DatabaseUrl = text.parse().unwrap();
            assert_eq!(url.driver(), driver);
            assert!(!format!("{url:?}").contains("password"));
        }
        let h2: DatabaseUrl = "jdbc:h2:mem:pets".parse().unwrap();
        assert_eq!(h2.h2_name(), Some("pets"));
        assert!(h2.postgres_options().is_err());
        let postgres: DatabaseUrl = "jdbc:postgresql:pets".parse().unwrap();
        let options = postgres.postgres_options().unwrap();
        assert_eq!(options.get_host(), "localhost");
        assert_eq!(options.get_database(), Some("pets"));
    }

    #[test]
    fn validates_decoded_option_names_without_parsing_fragments_as_query_parameters() {
        let pg: DatabaseUrl =
            "postgres://localhost/db?options%5Bsearch_path%5D=petclinic#test?not_an_option=x"
                .parse()
                .unwrap();
        assert!(pg.postgres_options().is_ok());
        let pg: DatabaseUrl = "postgres://localhost/db?%75nknown=1".parse().unwrap();
        assert!(pg.postgres_options().is_err());
        let mysql: DatabaseUrl = "jdbc:mysql://localhost/db?%73sl-mode=DISABLED"
            .parse()
            .unwrap();
        assert!(mysql.mysql_options().is_ok());
        let mysql: DatabaseUrl = "jdbc:mysql://localhost/db?%75nknown=1".parse().unwrap();
        assert!(mysql.mysql_options().is_err());
    }

    #[test]
    fn rejects_unsupported_urls() {
        for text in [
            "jdbc:sqlite:db",
            "jdbc:h2:file:db",
            "jdbc:h2:tcp://localhost/db",
            "jdbc:h2:mem",
            "jdbc:h2:mem:a;MODE=Oracle",
            "jdbc:h2:mem:a;DB_CLOSE_DELAY=-1;DB_CLOSE_DELAY=-1",
            "jdbc:mysql:/db",
            "jdbc:postgresql://db1,db2/db",
            "jdbc:mariadb://db/pets#fragment",
        ] {
            assert!(text.parse::<DatabaseUrl>().is_err(), "{text}");
        }
    }
}
