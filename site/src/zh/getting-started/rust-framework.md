---
title: Rust 框架
description: 直接在 Rust 中使用 spring-ultrafast 运行时，以属性宏的形式沿用 Spring 的编程模型。
---

# Rust 框架 {#rust-framework}

drop-in 构建所面向的运行时，也可以直接在 Rust 中使用。每个 Spring 概念都保留了原有的角色，通常连名字也一样：注解变成同名的 `snake_case` 属性宏（`@Service` → `#[service]`、`@GetMapping("/x")` → `#[get_mapping("/x")]`、`@Transactional` → `#[transactional]`），而 `ApplicationContext`、`Environment`、`TransactionTemplate`、`RowMapper` 和 `@ExceptionHandler` 的作用与在 Spring 中相同。

这条路径适用于 Rust 项目，也适合现在就想试用运行时的人。它不是 drop-in 路径：使用构建插件时，Java 应用无需重写。

## 环境要求 {#requirements}

- Rust 1.88 或更高版本（edition 2024）。
- 数据库相关示例需要 PostgreSQL。
- 各 crate 尚未发布到 crates.io，请使用 Git 仓库。

## 创建项目 {#create}

安装 CLI 并生成一个起步项目：

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
ultrafast new hello-app
cd hello-app
cargo test
cargo run
```

在另一个终端中：

```sh
curl --fail http://127.0.0.1:8080/hello
# Hello from Ultrafast!
```

生成的包是一个独立的 Cargo 工作区，依赖于固定在某个 Git 修订版本上的门面 crate `ultrafast`。首次构建后，请提交生成的 `Cargo.lock`。关于命名、feature 和本地检出，请参见 [ultrafast CLI](./cli.md#new)。

生成的文件：

- `src/main.rs` 启动应用上下文和内嵌的 HTTP 服务器。
- `src/hello.rs` 定义 `GET /hello` 控制器。
- `resources/application.yml` 配置问候语、地址和端口。它在构建时被嵌入二进制；可以用 `cargo run -- --server.port=8081` 覆盖端口。
- `src/tests.rs` 让请求经过真实的控制器进行分发，而无需打开端口。

## 添加到现有 crate {#existing-crate}

把仓库克隆到你的项目旁边，添加门面 crate 并启用所需的 feature。下面的示例参照了 [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/blob/main/apps/petclinic/Cargo.toml)：

```toml
[dependencies]
ultrafast = { path = "../spring-ultrafast/crates/ultrafast", features = ["webmvc", "web", "tx", "jdbc", "orm"] }
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros"] }
serde = { version = "1", features = ["derive"] }
```

而 `ultrafast new` 写入的是固定到某个修订版本的 Git 依赖，因此它生成的项目无需本地检出即可构建。

在 crate 根中给一个结构体加上 `#[application]`（相当于你的 `@SpringBootApplication`），然后在 `main` 中启动上下文：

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

`run` 会构建 `Environment`（命令行参数、环境变量、`application-{profile}.yml`、`application.yml`、默认值），按依赖顺序创建 Bean，然后启动服务器。

## Bean 与注入 {#beans}

摘自 [`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/blob/main/examples/hello-di/src/main.rs)：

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

依赖以 `Arc<T>` 字段的形式声明。如果缺少 `UserRepository`，这个 crate 将无法通过编译：

```text
error: NoSuchBeanDefinitionException: field `repository` of `GreetingService` … requires a bean
       of type `UserRepository`, but no #[component]/#[bean] in this crate provides one
```

宏一次只能看到一个 crate。来自其他 crate 的 Bean，或依赖于启动时所选 profile 的 Bean，会在上下文启动时检查，报错中给出的是同一个 Spring 异常名。

## 注解对照 {#annotations}

最常用的注解：

| Spring | spring-ultrafast |
|---|---|
| `@SpringBootApplication` + `SpringApplication.run` | `#[application] struct App;` + `ultrafast::context::run::<App>().await` |
| `@Component`, `@Service`, `@Repository`, `@Controller` | `#[component]`, `#[service]`, `#[repository]`, `#[controller]` |
| `@Configuration` + `@Bean` | `#[configuration]`（加在结构体及其 `impl` 上）+ `#[bean]` |
| `@RestController`, `@GetMapping`, `@PostMapping` | `#[rest_controller]`, `#[get_mapping]`, `#[post_mapping]` |
| `@PathVariable`, `@RequestParam`, `@RequestBody` | `#[path_variable]`, `#[request_param]`, `#[request_body]` |
| `@Transactional` | `#[transactional]` |
| `@Cacheable`, `@Scheduled`, `@Async` | `#[cacheable]`, `#[scheduled]`, `#[async_method]` |

包含所有受支持属性的完整对照表见 [`docs/annotation-mapping.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/annotation-mapping.md)。

## 示例 {#examples}

| 示例 | 演示内容 |
|---|---|
| [`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-di) | 编译期装配的 Bean、`@PostConstruct` 和 `@PreDestroy` |
| [`examples/hello-config`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-config) | 带 `dev` profile 的 `application.yml`、`#[value]`、`#[profile]`、`#[configuration_properties]`、`#[event_listener]` |
| [`examples/hello-web`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-web) | REST 控制器、校验、异常处理器、拦截器、静态文件；也是 hello-web 差分测试中的 Rust 一侧 |
| [`examples/tx-demo`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/tx-demo) | 在 PostgreSQL 上演示一笔提交成功的转账和一笔回滚的转账 |
| [`examples/reactive`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/reactive) | WebFlux：`Future` 和 `Stream` 处理器、NDJSON 和服务器发送事件（SSE） |
| [`examples/chat`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/chat) | 基于 WebSocket 的 STOMP，配合简单消息代理 |
| [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) | 完整的 PetClinic 移植版，在 <Fact k="difftest.petclinic" /> 个用例上与 Java 版对比 |

<p class="uf-source">来源：<code>docs/getting-started.md</code>, <code>README.md</code>, <code>docs/annotation-mapping.md</code>, <code>examples/</code>, <code>docs/architecture.md</code>.</p>
