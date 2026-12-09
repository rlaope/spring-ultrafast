---
title: Rust 프레임워크
description: Spring의 프로그래밍 모델을 애트리뷰트 매크로로 제공하는 spring-ultrafast 런타임을 Rust에서 직접 사용합니다.
---

# Rust 프레임워크 {#rust-framework}

drop-in 빌드가 대상으로 하는 런타임은 Rust에서 직접 사용할 수도 있습니다. Spring의 모든 개념은 역할을 그대로 유지하고, 대개 이름도 유지합니다. 애노테이션은 같은 이름을 `snake_case`로 바꾼 애트리뷰트 매크로가 되고(`@Service` → `#[service]`, `@GetMapping("/x")` → `#[get_mapping("/x")]`, `@Transactional` → `#[transactional]`), `ApplicationContext`, `Environment`, `TransactionTemplate`, `RowMapper`, `@ExceptionHandler`는 Spring에서와 같은 일을 합니다.

이 경로는 Rust 프로젝트와, 지금 바로 런타임을 써 보려는 경우를 위한 것입니다. drop-in 경로가 아닙니다. 빌드 플러그인을 쓰는 경우 Java 애플리케이션을 다시 작성할 필요가 없습니다.

## 요구 사항 {#requirements}

- Rust 1.88 이상(edition 2024).
- 데이터베이스 예제용 PostgreSQL.
- 크레이트는 crates.io에 배포되지 않았습니다. Git 저장소를 사용하세요.

## 프로젝트 생성 {#create}

CLI를 설치하고 스타터 프로젝트를 생성합니다.

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
ultrafast new hello-app
cd hello-app
cargo test
cargo run
```

다른 터미널에서:

```sh
curl --fail http://127.0.0.1:8080/hello
# Hello from Ultrafast!
```

생성된 패키지는 독립된 Cargo 워크스페이스이며, 고정된 Git 리비전의 `ultrafast` 파사드 크레이트에 의존합니다. 첫 빌드 후 생성된 `Cargo.lock`을 커밋하세요. 이름, feature, 로컬 체크아웃에 대해서는 [ultrafast CLI](./cli.md#new)를 참고하세요.

생성되는 파일:

- `src/main.rs`는 애플리케이션 컨텍스트와 내장 HTTP 서버를 시작합니다.
- `src/hello.rs`는 `GET /hello` 컨트롤러를 정의합니다.
- `resources/application.yml`은 인사말, 주소, 포트를 설정합니다. 빌드 타임에 내장되며, 포트는 `cargo run -- --server.port=8081`로 덮어쓸 수 있습니다.
- `src/tests.rs`는 포트를 열지 않고 실제 컨트롤러로 요청을 디스패치합니다.

## 기존 크레이트에 추가 {#existing-crate}

프로젝트 옆에 저장소를 클론하고, 파사드를 추가한 뒤 필요한 feature를 켭니다. 이 예제는 [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/blob/main/apps/petclinic/Cargo.toml)을 따릅니다.

```toml
[dependencies]
ultrafast = { path = "../spring-ultrafast/crates/ultrafast", features = ["webmvc", "web", "tx", "jdbc", "orm"] }
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros"] }
serde = { version = "1", features = ["derive"] }
```

`ultrafast new`는 대신 리비전이 고정된 Git 의존성을 쓰므로, 생성된 프로젝트는 로컬 체크아웃 없이도 빌드됩니다.

크레이트 루트의 구조체 하나에 `#[application]`을 붙이고(`@SpringBootApplication`에 해당), `main`에서 컨텍스트를 시작합니다.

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

`run`은 `Environment`(명령줄 인자, 환경 변수, `application-{profile}.yml`, `application.yml`, 기본값)를 구성하고, 의존성 순서대로 빈을 생성한 뒤 서버를 시작합니다.

## 빈과 의존성 주입 {#beans}

[`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/blob/main/examples/hello-di/src/main.rs)에서 가져온 예제입니다.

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

의존성은 `Arc<T>` 필드로 선언합니다. `UserRepository`가 없으면 크레이트가 컴파일되지 않습니다.

```text
error: NoSuchBeanDefinitionException: field `repository` of `GreetingService` … requires a bean
       of type `UserRepository`, but no #[component]/#[bean] in this crate provides one
```

매크로는 한 번에 크레이트 하나만 봅니다. 다른 크레이트의 빈이나 시작 시점에 선택되는 프로파일에 따라 달라지는 빈은 컨텍스트가 시작될 때 검사되며, 이때의 오류도 같은 Spring 예외 이름을 사용합니다.

## 애노테이션 대응표 {#annotations}

가장 많이 쓰는 애노테이션은 다음과 같습니다.

| Spring | spring-ultrafast |
|---|---|
| `@SpringBootApplication` + `SpringApplication.run` | `#[application] struct App;` + `ultrafast::context::run::<App>().await` |
| `@Component`, `@Service`, `@Repository`, `@Controller` | `#[component]`, `#[service]`, `#[repository]`, `#[controller]` |
| `@Configuration` + `@Bean` | `#[configuration]`(구조체와 그 `impl`에 붙임) + `#[bean]` |
| `@RestController`, `@GetMapping`, `@PostMapping` | `#[rest_controller]`, `#[get_mapping]`, `#[post_mapping]` |
| `@PathVariable`, `@RequestParam`, `@RequestBody` | `#[path_variable]`, `#[request_param]`, `#[request_body]` |
| `@Transactional` | `#[transactional]` |
| `@Cacheable`, `@Scheduled`, `@Async` | `#[cacheable]`, `#[scheduled]`, `#[async_method]` |

지원하는 모든 속성이 포함된 전체 표는 [`docs/annotation-mapping.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/annotation-mapping.md)에 있습니다.

## 예제 {#examples}

| 예제 | 보여 주는 것 |
|---|---|
| [`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-di) | 컴파일 타임에 연결되는 빈, `@PostConstruct`와 `@PreDestroy` |
| [`examples/hello-config`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-config) | `dev` 프로파일이 있는 `application.yml`, `#[value]`, `#[profile]`, `#[configuration_properties]`, `#[event_listener]` |
| [`examples/hello-web`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-web) | REST 컨트롤러, 검증, 예외 핸들러, 인터셉터, 정적 파일. hello-web 차등 테스트의 Rust 쪽 |
| [`examples/tx-demo`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/tx-demo) | PostgreSQL에서 커밋되는 이체와 롤백되는 이체 |
| [`examples/reactive`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/reactive) | WebFlux: `Future` 및 `Stream` 핸들러, NDJSON과 서버 전송 이벤트(SSE) |
| [`examples/chat`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/chat) | 단순 브로커를 사용하는 WebSocket 위의 STOMP |
| [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) | 전체 PetClinic 포트, 케이스 <Fact k="difftest.petclinic" />개로 Java와 비교 |

<p class="uf-source">출처: <code>docs/getting-started.md</code>, <code>README.md</code>, <code>docs/annotation-mapping.md</code>, <code>examples/</code>, <code>docs/architecture.md</code>.</p>
