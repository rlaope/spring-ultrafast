---
title: Rust Framework
description: Use the spring-ultrafast runtime directly from Rust, with Spring's programming model as attribute macros.
---

# Rust Framework {#rust-framework}

The runtime that the drop-in build targets can also be used directly from Rust. Every Spring concept keeps its role, and usually its name: annotations become attribute macros with the same names in `snake_case` (`@Service` → `#[service]`, `@GetMapping("/x")` → `#[get_mapping("/x")]`, `@Transactional` → `#[transactional]`), and `ApplicationContext`, `Environment`, `TransactionTemplate`, `RowMapper` and `@ExceptionHandler` do what they do in Spring.

This path is for Rust projects and for trying the runtime today. It is not the drop-in path: a Java application does not need to be rewritten for the build plugin.

## Requirements {#requirements}

- Rust 1.88 or later (edition 2024).
- PostgreSQL for the database examples.
- The crates are not published to crates.io; use the Git repository.

## Create a project {#create}

Install the CLI and generate a starter:

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
ultrafast new hello-app
cd hello-app
cargo test
cargo run
```

In another terminal:

```sh
curl --fail http://127.0.0.1:8080/hello
# Hello from Ultrafast!
```

The generated package is its own Cargo workspace and depends on the `ultrafast` facade crate at a pinned Git revision. Commit the generated `Cargo.lock` after the first build. See [the ultrafast CLI](./cli.md#new) for names, features and local checkouts.

The generated files:

- `src/main.rs` starts the application context and the embedded HTTP server.
- `src/hello.rs` defines the `GET /hello` controller.
- `resources/application.yml` sets the greeting, address and port. It is embedded at build time; override the port with `cargo run -- --server.port=8081`.
- `src/tests.rs` dispatches a request through the real controller without opening a port.

## Add to an existing crate {#existing-crate}

Clone the repository next to your project, add the facade and enable the features you need. This example follows [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/blob/main/apps/petclinic/Cargo.toml):

```toml
[dependencies]
ultrafast = { path = "../spring-ultrafast/crates/ultrafast", features = ["webmvc", "web", "tx", "jdbc", "orm"] }
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros"] }
serde = { version = "1", features = ["derive"] }
```

`ultrafast new` writes a Git dependency pinned to a revision instead, so its projects build without a local checkout.

Put `#[application]` on one struct in the crate root (your `@SpringBootApplication`) and start the context from `main`:

```rust
use ultrafast::application;

#[application]
pub struct HelloWebApplication;

#[tokio::main]
async fn main() {
    if let Err(e) = ultrafast::context::run::<HelloWebApplication>().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
```

`run` builds the `Environment` (command-line arguments, environment variables, `application-{profile}.yml`, `application.yml`, defaults), creates the beans in dependency order and starts the server.

## Beans and injection {#beans}

From [`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/blob/main/examples/hello-di/src/main.rs):

```rust
use std::sync::Arc;
use ultrafast::{application, configuration, repository, service};

pub struct Greeting { pub template: &'static str }

#[configuration]
pub struct GreetingConfig;

#[configuration]
impl GreetingConfig {
    #[bean]
    fn greeting(&self) -> Greeting {
        Greeting { template: "Hello, {}!" }
    }
}

#[repository]
pub struct UserRepository;

#[service]
pub struct GreetingService {
    repository: Arc<UserRepository>,
    greeting: Arc<Greeting>,
}

#[application]
pub struct HelloDi;
```

Dependencies are `Arc<T>` fields. If `UserRepository` were missing, the crate would not compile:

```text
error: NoSuchBeanDefinitionException: field `repository` of `GreetingService` … requires a bean
       of type `UserRepository`, but no #[component]/#[bean] in this crate provides one
```

The macro sees one crate at a time. A bean from another crate, or one that depends on a profile chosen at startup, is checked when the context starts, and the error names the same Spring exception.

## Annotation mapping {#annotations}

The most common annotations:

| Spring | spring-ultrafast |
|---|---|
| `@SpringBootApplication` + `SpringApplication.run` | `#[application] struct App;` + `ultrafast::context::run::<App>().await` |
| `@Component`, `@Service`, `@Repository`, `@Controller` | `#[component]`, `#[service]`, `#[repository]`, `#[controller]` |
| `@Configuration` + `@Bean` | `#[configuration]` (on the struct and its `impl`) + `#[bean]` |
| `@RestController`, `@GetMapping`, `@PostMapping` | `#[rest_controller]`, `#[get_mapping]`, `#[post_mapping]` |
| `@PathVariable`, `@RequestParam`, `@RequestBody` | `#[path_variable]`, `#[request_param]`, `#[request_body]` |
| `@Transactional` | `#[transactional]` |
| `@Cacheable`, `@Scheduled`, `@Async` | `#[cacheable]`, `#[scheduled]`, `#[async_method]` |

The full table, with every supported attribute, is in [`docs/annotation-mapping.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/annotation-mapping.md).

## Examples {#examples}

| Example | Shows |
|---|---|
| [`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-di) | Beans wired at compile time, `@PostConstruct` and `@PreDestroy` |
| [`examples/hello-config`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-config) | `application.yml` with a `dev` profile, `#[value]`, `#[profile]`, `#[configuration_properties]`, `#[event_listener]` |
| [`examples/hello-web`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-web) | REST controllers, validation, exception handlers, interceptors, static files; the Rust side of the hello-web differential test |
| [`examples/tx-demo`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/tx-demo) | A transfer that commits and one that rolls back, on PostgreSQL |
| [`examples/reactive`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/reactive) | WebFlux: `Future` and `Stream` handlers, NDJSON and server-sent events |
| [`examples/chat`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/chat) | STOMP over WebSocket with a simple broker |
| [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) | The full PetClinic port, compared with Java on <Fact k="difftest.petclinic" /> cases |

<p class="uf-source">Sources: <code>docs/getting-started.md</code>, <code>README.md</code>, <code>docs/annotation-mapping.md</code>, <code>examples/</code>, <code>docs/architecture.md</code>.</p>
