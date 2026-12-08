# PetClinic on spring-ultrafast

A port of [spring-petclinic](https://github.com/spring-projects/spring-petclinic) (Spring Boot
4.2, Java) to spring-ultrafast. Same routes, same templates, same validation messages, same
PostgreSQL schema and data, checked response by response against the Java app by
`difftest/petclinic/run.sh`.

```sh
cd apps/petclinic
cargo run -p petclinic -- \
  --spring.datasource.url=jdbc:postgresql://localhost:5432/petclinic \
  --spring.datasource.username=petclinic --spring.datasource.password=petclinic
# http://localhost:8080
```

The schema and data are loaded at startup (`spring.sql.init.mode=always`, as in the Java
`postgres` profile; set it to `never` to skip). Without `spring.datasource.url` the app uses
`DATABASE_URL`, then the local `ultrafast` database.

## How it maps to the Java app

| Java (spring-petclinic) | Rust (`apps/petclinic/src`) |
|---|---|
| `@Controller OwnerController`, `PetController`, `VisitController`, `VetController`, `WelcomeController`, `CrashController` | `#[controller]` beans in `controller.rs`, same `#[get_mapping]`/`#[post_mapping]` routes |
| `OwnerRepository`, `PetTypeRepository`, `VetRepository` (Spring Data JPA) | `#[repository]` beans over `JdbcTemplate` in `repository.rs`, `#[transactional(read_only)]` finders |
| `@Transactional` `save`/`saveAndFlush` | `#[service] ClinicService` with `#[transactional]` methods (`service.rs`) |
| Bean Validation, `PetValidator`, `PetTypeFormatter`, `WebDataBinder` | `binding.rs` (Hibernate Validator's message bundles are embedded) |
| Thymeleaf templates | `templates/` (minijinja), rendered by a `ViewResolver` bean (`view.rs`) |
| `WebConfiguration` (`?lang=`, session locale), `messages*.properties` | `web.rs`, `i18n.rs` |
| Spring Boot auto-configuration (DataSource, tx manager, JdbcTemplate, SQL init, static resources) | `#[configuration] DataConfig`, `SqlInitializer`, `ResourceController` (`config.rs`) |
| `BasicErrorController` + `error.html` | `#[controller_advice] ErrorController` (`error.rs`) |

Not ported: the `@Cacheable("vets")` cache (spring-ultrafast's cache abstraction is a later
slice), Actuator endpoints, the H2/MySQL profiles.

## Licenses

The templates (`templates/`, converted from Thymeleaf), static assets (`static/resources/`),
SQL scripts (`resources/db/postgres/`) and message bundles (`resources/messages/`) come from
spring-petclinic, Copyright the original authors, Apache License 2.0. The validation message
bundles (`resources/validation/`) come from Hibernate Validator (Apache License 2.0), and
`resources/HtmlCharacterEntityReferences.properties` from Spring Framework (Apache License
2.0). `static/webjars/` holds Bootstrap 5.3.9 (MIT, see its `LICENSE`) and Font Awesome 4.7.0
(CSS under MIT, fonts under SIL OFL 1.1), as served by the Java app's webjars.
