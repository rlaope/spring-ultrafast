//! Build JDBC auto-configuration from linked classpath facts and packed SQL.
use ultrafast_boot::{Plan, jdbc::SqlResources, unsupported};
use ultrafast_context::StandardEnvironment;
use ultrafast_translate::runtime::{AnnotationSite, AppMetadata};

const JDBC: &str = "org.springframework.boot.jdbc.autoconfigure.DataSourceAutoConfiguration";
const H2: &str = "org.h2.Driver";
pub(super) const POSTGRES: &str = "org.postgresql.Driver";

#[derive(Clone, Copy, Default)]
pub(super) struct Drivers {
    h2: bool,
    postgres: bool,
}

impl Drivers {
    pub(super) fn available(self) -> bool {
        self.h2 || self.postgres
    }

    pub(super) fn validate(
        self,
        env: &StandardEnvironment,
        site: &AnnotationSite,
    ) -> Result<(), String> {
        if !self.available() {
            return Ok(());
        }
        let source_error = |what: &str| unsupported("UF0100", what, site.file, site.line);
        let property = |key| {
            env.get_property(key)
                .map_err(|e| source_error(&e.to_string()))
        };
        let url = match property("spring.datasource.hikari.jdbc-url")? {
            Some(url) => Some(url),
            None => property("spring.datasource.url")?,
        };
        match url.as_deref() {
            None if self.h2 => Ok(()),
            Some(url) if url.starts_with("jdbc:h2:mem:") && self.h2 => Ok(()),
            Some(url) if url.starts_with("jdbc:postgresql:") && self.postgres => Ok(()),
            _ => Err(source_error(
                "translated JDBC requires an active H2 in-memory or PostgreSQL URL and its matching classpath driver",
            )),
        }
    }
}

pub(super) fn add_jdbc(
    plan: Plan,
    metadata: &AppMetadata,
    site: &AnnotationSite,
) -> Result<(Plan, Drivers), String> {
    let has = |binary_name| {
        metadata
            .classpath
            .iter()
            .any(|class| class.binary_name == binary_name)
    };
    if !has(JDBC) {
        return Ok((plan, Drivers::default()));
    }
    let drivers = Drivers {
        h2: has(H2),
        postgres: has(POSTGRES),
    };
    if !drivers.available() {
        return Err(unsupported(
            "UF0100",
            "translated JDBC auto-configuration requires H2 or PostgreSQL on the classpath",
            site.file,
            site.line,
        ));
    }
    let mut sql = SqlResources::new();
    for resource in metadata.resources {
        if resource.path.ends_with(".sql") {
            let content = std::str::from_utf8(resource.bytes)
                .map_err(|e| unsupported("UF0300", &e.to_string(), resource.origin, 1))?;
            sql = sql.packaged_at(resource.path, resource.origin, content);
        } else if resource.path == "application.properties"
            && let Ok(text) = std::str::from_utf8(resource.bytes)
        {
            for (line, text) in text.lines().enumerate() {
                let Some((key, _)) = text.trim_start().split_once(['=', ':']) else {
                    continue;
                };
                let key = key.trim_end();
                if ["spring.datasource.", "spring.sql.init.", "spring.jdbc."]
                    .iter()
                    .any(|prefix| key.starts_with(prefix))
                {
                    sql = sql.property_origin(key, resource.origin, line + 1);
                }
            }
        }
    }
    Ok((ultrafast_boot::jdbc::register(plan, sql), drivers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ultrafast_boot::web::BlockingRuntime;
    use ultrafast_boot::{BootEnvironment, SpringApplication, jdbc::JdbcTemplate};
    use ultrafast_context::DefaultListableBeanFactory;
    use ultrafast_translate::runtime::{ClasspathClass, PackedResource, Retention};

    #[test]
    fn classpath_selected_h2_applies_packed_schema_and_data() {
        let annotation = AnnotationSite {
            target: "Probe",
            name: "org.springframework.boot.autoconfigure.SpringBootApplication",
            file: "Probe.java",
            line: 1,
            retention: Retention::Runtime,
            arguments: &[],
        };
        let mut input = AppMetadata {
            classes: &[],
            boot_calls: &[],
            classpath: &[ClasspathClass {
                binary_name: JDBC,
                entry: "spring-boot-jdbc.jar",
            }],
            resources: &[
                PackedResource {
                    path: "schema.sql",
                    origin: "src/main/resources/schema.sql",
                    bytes: b"CREATE TABLE entries (id BIGINT PRIMARY KEY, label VARCHAR(24));",
                },
                PackedResource {
                    path: "data.sql",
                    origin: "src/main/resources/data.sql",
                    bytes: b"INSERT INTO entries VALUES (1, 'first'), (2, 'second');",
                },
            ],
        };
        let rejected = add_jdbc(Plan::new(), &input, &annotation).err().unwrap();
        assert!(
            rejected.contains("requires H2 or PostgreSQL on the classpath at Probe.java:1"),
            "{rejected}"
        );
        assert!(
            rejected.contains("issues/new?template=unsupported-api.yml"),
            "{rejected}"
        );
        input.classpath = &[
            ClasspathClass {
                binary_name: JDBC,
                entry: "spring-boot-jdbc.jar",
            },
            ClasspathClass {
                binary_name: H2,
                entry: "h2.jar",
            },
        ];
        let (plan, selected) = add_jdbc(Plan::new(), &input, &annotation).unwrap();
        assert!(selected.available());
        let env = BootEnvironment::new().without_system_environment().embedded(
            "application.properties", "spring.main.banner-mode=off\nspring.datasource.url=jdbc:h2:mem:translated-boot-test;DB_CLOSE_DELAY=-1\nspring.sql.init.mode=always\n",
        );
        let names = plan
            .evaluate_build(
                &env.clone().build().unwrap(),
                &DefaultListableBeanFactory::new(),
            )
            .unwrap();
        assert!(
            names
                .iter()
                .any(|name| name == ultrafast_boot::jdbc::SQL_INIT)
        );
        let runtime = BlockingRuntime::new().unwrap();
        let context = runtime
            .block_on(SpringApplication::new(plan).environment(env).run())
            .unwrap();
        let template = context.get_bean::<JdbcTemplate>().unwrap();
        assert_eq!(
            runtime
                .block_on(template.query_for_i64("SELECT COUNT(*) FROM entries", &[]))
                .unwrap(),
            2
        );
        runtime.block_on(context.close_async());
    }
}
