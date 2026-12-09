---
title: Rust フレームワーク
description: spring-ultrafast のランタイムを Rust から直接使用します。Spring のプログラミングモデルは属性マクロとして提供されます。
---

# Rust フレームワーク {#rust-framework}

ドロップインビルドが対象とするランタイムは、Rust から直接使用することもできます。Spring の各概念は役割を保ち、たいていは名前もそのままです。アノテーションは同じ名前を `snake_case` にした属性マクロになり（`@Service` → `#[service]`、`@GetMapping("/x")` → `#[get_mapping("/x")]`、`@Transactional` → `#[transactional]`）、`ApplicationContext`、`Environment`、`TransactionTemplate`、`RowMapper`、`@ExceptionHandler` は Spring と同じ働きをします。

この方法は、Rust のプロジェクト向け、そして現時点でランタイムを試すためのものです。ドロップインの経路ではありません。ビルドプラグインを使う場合、Java アプリケーションを書き直す必要はありません。

## 要件 {#requirements}

- Rust 1.88 以降（edition 2024）。
- データベースのサンプル用の PostgreSQL。
- クレートは crates.io に公開されていません。Git リポジトリを使用してください。

## プロジェクトを作成する {#create}

CLI をインストールし、スタータープロジェクトを生成します。

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
ultrafast new hello-app
cd hello-app
cargo test
cargo run
```

別のターミナルで次を実行します。

```sh
curl --fail http://127.0.0.1:8080/hello
# Hello from Ultrafast!
```

生成されたパッケージはそれ自体が独立した Cargo ワークスペースで、固定された Git リビジョンの `ultrafast` ファサードクレートに依存します。最初のビルドの後、生成された `Cargo.lock` をコミットしてください。名前、フィーチャー、ローカルのチェックアウトについては [ultrafast CLI](./cli.md#new) を参照してください。

生成されるファイル:

- `src/main.rs` はアプリケーションコンテキストと組み込み HTTP サーバーを起動します。
- `src/hello.rs` は `GET /hello` のコントローラーを定義します。
- `resources/application.yml` は挨拶文、アドレス、ポートを設定します。このファイルはビルド時に埋め込まれます。ポートは `cargo run -- --server.port=8081` で上書きできます。
- `src/tests.rs` は、ポートを開かずに実際のコントローラーを通してリクエストをディスパッチします。

## 既存のクレートに追加する {#existing-crate}

プロジェクトの隣にリポジトリをクローンし、ファサードを追加して、必要なフィーチャーを有効にします。この例は [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/blob/main/apps/petclinic/Cargo.toml) にならっています。

```toml
[dependencies]
ultrafast = { path = "../spring-ultrafast/crates/ultrafast", features = ["webmvc", "web", "tx", "jdbc", "orm"] }
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros"] }
serde = { version = "1", features = ["derive"] }
```

`ultrafast new` は代わりにリビジョンを固定した Git 依存関係を書き込むため、生成されたプロジェクトはローカルのチェックアウトなしでビルドできます。

クレートのルートにある構造体の 1 つに `#[application]` を付け（これが `@SpringBootApplication` にあたります）、`main` からコンテキストを起動します。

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

`run` は `Environment`（コマンドライン引数、環境変数、`application-{profile}.yml`、`application.yml`、デフォルト値）を構築し、依存関係の順に Bean を作成して、サーバーを起動します。

## Bean と注入 {#beans}

[`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/blob/main/examples/hello-di/src/main.rs) より:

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

依存関係は `Arc<T>` 型のフィールドです。`UserRepository` が存在しなければ、クレートはコンパイルできません。

```text
error: NoSuchBeanDefinitionException: field `repository` of `GreetingService` … requires a bean
       of type `UserRepository`, but no #[component]/#[bean] in this crate provides one
```

マクロは一度に 1 つのクレートしか見ることができません。別のクレートの Bean や、起動時に選択されるプロファイルに依存する Bean は、コンテキストの起動時にチェックされ、そのエラーにも同じ Spring の例外名が使われます。

## アノテーションの対応 {#annotations}

よく使われるアノテーション:

| Spring | spring-ultrafast |
|---|---|
| `@SpringBootApplication` + `SpringApplication.run` | `#[application] struct App;` + `ultrafast::context::run::<App>().await` |
| `@Component`, `@Service`, `@Repository`, `@Controller` | `#[component]`, `#[service]`, `#[repository]`, `#[controller]` |
| `@Configuration` + `@Bean` | `#[configuration]`（構造体とその `impl` に付ける） + `#[bean]` |
| `@RestController`, `@GetMapping`, `@PostMapping` | `#[rest_controller]`, `#[get_mapping]`, `#[post_mapping]` |
| `@PathVariable`, `@RequestParam`, `@RequestBody` | `#[path_variable]`, `#[request_param]`, `#[request_body]` |
| `@Transactional` | `#[transactional]` |
| `@Cacheable`, `@Scheduled`, `@Async` | `#[cacheable]`, `#[scheduled]`, `#[async_method]` |

サポートされているすべての属性を含む完全な表は [`docs/annotation-mapping.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/annotation-mapping.md) にあります。

## サンプル {#examples}

| サンプル | 内容 |
|---|---|
| [`examples/hello-di`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-di) | コンパイル時に結線される Bean、`@PostConstruct` と `@PreDestroy` |
| [`examples/hello-config`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-config) | `dev` プロファイルを含む `application.yml`、`#[value]`、`#[profile]`、`#[configuration_properties]`、`#[event_listener]` |
| [`examples/hello-web`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/hello-web) | REST コントローラー、バリデーション、例外ハンドラー、インターセプター、静的ファイル。hello-web 差分テストの Rust 側 |
| [`examples/tx-demo`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/tx-demo) | PostgreSQL 上で、コミットされる送金とロールバックされる送金 |
| [`examples/reactive`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/reactive) | WebFlux: `Future` と `Stream` のハンドラー、NDJSON と Server-Sent Events |
| [`examples/chat`](https://github.com/rlaope/spring-ultrafast/tree/main/examples/chat) | シンプルブローカーを使った WebSocket 上の STOMP |
| [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) | PetClinic の完全な移植版。<Fact k="difftest.petclinic" /> ケースで Java と比較 |

<p class="uf-source">出典: <code>docs/getting-started.md</code>, <code>README.md</code>, <code>docs/annotation-mapping.md</code>, <code>examples/</code>, <code>docs/architecture.md</code>.</p>
