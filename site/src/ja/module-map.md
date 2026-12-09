---
title: モジュールマップ
description: Spring の各モジュール、その代わりとなる Rust クレート、その状態、そして Spring と比較するためのテストを示します。
---

# モジュールマップ {#module-map}

Spring の各モジュールは Rust クレートに対応するか、その役割がビルドに移るためにコンパイル時マクロに吸収されています。ファサードクレート `ultrafast` は、同じ短い名前（`web`、`webmvc`、`tx`、`jdbc` など）の cargo フィーチャーの背後で各クレートを再エクスポートします。

このページで使用する状態:

- **部分実装**: クレートは動作し、テストとサンプルがあり、既知の不足点が `docs/compat/` に記載されています。Spring の適用可能なテストをすべてパスしているモジュールはまだありません。
- **吸収済み**: モジュールの役割がコンパイル時に行われるため、ランタイムクレートはありません。
- **実験的**: ネイティブランタイムのアダプターは存在しますが、このモジュールについての手を加えていない Java の構成はまだ変換されません。

「移植済み」列は、アップストリームテストのうち Rust に移植されてパスしているものの割合です。値は [`compat/compat.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/compat.json) から取得しています。数え方のルールは [互換性](./compatibility.md#ledger) を参照してください。

<div class="uf-modules">

## Spring Framework {#framework}

### コアコンテナー {#core-container}

| Spring モジュール | Rust クレート | 状態 | 移植済み | 動作するもの |
|---|---|---|---:|---|
| `spring-core` | `ultrafast-core` | 部分実装 | <Fact k="module.spring-core.passing" /> / <Fact k="module.spring-core.total" /> | 型キー、`OrderComparator`、`ConversionService`、リソース、`Environment`、プロパティソース、プレースホルダー、プロファイル |
| `spring-beans` | `ultrafast-beans` | 部分実装 | <Fact k="module.spring-beans.passing" /> / <Fact k="module.spring-beans.total" /> | `DefaultListableBeanFactory`: primary/fallback/priority による解決、スコープ、エイリアス、ライフサイクル、ポストプロセッサー、`ObjectProvider` |
| `spring-context` | `ultrafast-context` + `ultrafast-macros` | 部分実装 | <Fact k="module.spring-context.passing" /> / <Fact k="module.spring-context.total" /> | `ApplicationContext`、ステレオタイプ、`@Configuration`/`@Bean`、`@Value`、`@Profile`、`@ConfigurationProperties`、イベント、`SmartLifecycle`、コンパイル時の依存グラフチェック |
| `spring-context-indexer` | `ultrafast-macros` に吸収 | 吸収済み | <Fact k="module.spring-context-indexer.passing" /> / <Fact k="module.spring-context-indexer.total" /> | 登録がビルド時に行われるため、生成すべきインデックスはありません |
| `spring-context-support` | `ultrafast-context-support` | 部分実装 | <Fact k="module.spring-context-support.passing" /> / <Fact k="module.spring-context-support.total" /> | moka 上の `@Cacheable`/`@CachePut`/`@CacheEvict`、`@Scheduled`（固定レート、固定遅延、cron）、`@Async`、SMTP メール |
| `spring-expression` | `ultrafast-expression` | 部分実装 | <Fact k="module.spring-expression.passing" /> / <Fact k="module.spring-expression.total" /> | SpEL のパーサーと評価器: 演算子、選択と射影、テンプレート、レジストリ経由の `T(..)` と `@bean` |
| `spring-instrument` | 属性マクロに吸収 | 吸収済み | <Fact k="module.spring-instrument.passing" /> / <Fact k="module.spring-instrument.total" /> | JVM エージェントやロード時ウィービングはありません。マクロがコンパイル時にウィービングします |

**Spring との比較方法**

- `spring-core`: `DefaultConversionServiceTests`、`StandardEnvironmentTests`、`ProfilesTests`、`PropertySourcesPropertyResolverTests` などのアップストリームテストを移植
- `spring-beans`: `DefaultListableBeanFactoryTests`、`AutowiredAnnotationBeanPostProcessorTests`、`CustomEditorTests` を移植
- `spring-context`: `ConfigurationClassPostProcessorTests`、`GenericApplicationContextTests`、`AnnotationConfigApplicationContextTests` を移植。`crates/ultrafast-macros/tests/ui/` の `trybuild` によるコンパイル失敗テストで、Bean の欠落、曖昧な Bean、循環に対するエラーを固定
- `spring-context-support`: `CronExpressionTests`、`TransactionAwareCacheDecoratorTests`、キャッシュマネージャーのテストを移植
- `spring-expression`: `ParsingTests`、`SpelDocumentationTests`、`OperatorTests` を移植

### AOP とトランザクション {#aop-tx}

| Spring モジュール | Rust クレート | 状態 | 移植済み | 動作するもの |
|---|---|---|---:|---|
| `spring-aop` | `ultrafast-aop` | 部分実装 | <Fact k="module.spring-aop.passing" /> / <Fact k="module.spring-aop.total" /> | before/after/around アドバイスを持つ `#[aspect]`、AspectJ スタイルのポイントカット、コンパイル時ウィービング（同じクレートのアスペクトのみ） |
| `spring-aspects` | `ultrafast-aspects` | 部分実装 | <Fact k="module.spring-aspects.passing" /> / <Fact k="module.spring-aspects.total" /> | `AnnotationTransactionAspect`（`#[transactional]` のウィービング） |
| `spring-tx` | `ultrafast-tx` | 部分実装 | <Fact k="module.spring-tx.passing" /> / <Fact k="module.spring-tx.total" /> | `PlatformTransactionManager` エンジン、7 つの伝播モードすべて、ロールバックルール、`TransactionTemplate`、同期処理。トランザクションの状態は tokio のタスクローカルに保持 |

**Spring との比較方法**

- `spring-aop`: `AspectJExpressionPointcutTests`、`MethodMatchersTests`、および `CglibAopProxyKotlinTests` と `JdkDynamicAopProxyKotlinTests` のプロキシ動作に関するケースを移植
- `spring-aspects`: `TransactionAspectTests` を移植
- `spring-tx`: `AbstractTransactionAspectTests`、`TransactionSupportTests` とそのリアクティブ版を移植

### データアクセス {#data-access}

| Spring モジュール | Rust クレート | 状態 | 移植済み | 動作するもの |
|---|---|---|---:|---|
| `spring-jdbc` | `ultrafast-jdbc` | 部分実装 | <Fact k="module.spring-jdbc.passing" /> / <Fact k="module.spring-jdbc.total" /> | `JdbcTemplate`、`NamedParameterJdbcTemplate`、`SimpleJdbcInsert`、`DataSourceTransactionManager`、SQLSTATE の変換。PostgreSQL、MySQL、MariaDB。H2 の初期化スクリプトを SQLite 向けにコンパイル |
| `spring-r2dbc` | `ultrafast-r2dbc` | 部分実装 | <Fact k="module.spring-r2dbc.passing" /> / <Fact k="module.spring-r2dbc.total" /> | `DatabaseClient`、バインドマーカー、名前付きパラメーター、`R2dbcTransactionManager` |
| `spring-orm` | `ultrafast-orm` | 部分実装 | <Fact k="module.spring-orm.passing" /> / <Fact k="module.spring-orm.total" /> | エンティティとリポジトリのマクロ、CRUD、派生クエリと名前付きクエリ、ページング、明示的なリレーションのロード。JPA プロバイダーと遅延プロキシはなし |
| `spring-oxm` | `ultrafast-oxm` | 部分実装 | <Fact k="module.spring-oxm.passing" /> / <Fact k="module.spring-oxm.total" /> | serde と quick-xml 上の `Marshaller`/`Unmarshaller`、`application/xml` コーデック |

**Spring との比較方法**

- `spring-jdbc`: `JdbcTemplateTests`、`JdbcTemplateQueryTests`、`DataSourceTransactionManagerTests` を移植。`Database CI` ワークフローがこれらのスイートを PostgreSQL 17、MySQL 8.4、MariaDB 11.4 に対して実行し、PetClinic の行を実際の H2 と比較
- `spring-r2dbc`: `NamedParameterUtilsTests`、`DefaultDatabaseClientTests`、バインドマーカーのテストを移植。データベース統合テスト
- `spring-orm`: `JpaTransactionManagerTests` と `AbstractContainerEntityManagerFactoryIntegrationTests` のケースを PostgreSQL に対して移植。PetClinic のリポジトリ
- `spring-oxm`: `XStreamMarshallerTests` と `Jaxb2MarshallerTests` のケースを移植

### Web {#web}

| Spring モジュール | Rust クレート | 状態 | 移植済み | 動作するもの |
|---|---|---|---:|---|
| `spring-web` | `ultrafast-web` | 部分実装 | <Fact k="module.spring-web.passing" /> / <Fact k="module.spring-web.total" /> | HTTP モデル、`MediaType` のネゴシエーション、`PathPattern`、コーデック、CORS、`UriComponentsBuilder`、`RestClient` |
| `spring-webmvc` | `ultrafast-webmvc` + `ultrafast-web-macros` | 部分実装 | <Fact k="module.spring-webmvc.passing" /> / <Fact k="module.spring-webmvc.total" /> | hyper 上の `DispatcherServlet` パイプライン、`@RestController`、引数リゾルバー、バリデーション、`@ExceptionHandler`/`@ControllerAdvice`、インターセプター、ビューリゾルバー |
| `spring-webflux` | `ultrafast-webflux` | 部分実装 | <Fact k="module.spring-webflux.passing" /> / <Fact k="module.spring-webflux.total" /> | ルーター関数、`ServerRequest`/`ServerResponse`、SSE とストリーミング、`WebFilter`、`WebClient`、アノテーションベースのコントローラー |
| `spring-websocket` | `ultrafast-websocket` | 部分実装 | <Fact k="module.spring-websocket.passing" /> / <Fact k="module.spring-websocket.total" /> | `WebSocketHandler`、オリジンチェック付きハンドシェイク、WebSocket 上の STOMP（SockJS はなし） |

**Spring との比較方法**

- `spring-web`: `UriComponentsBuilderTests`、`PathPatternTests`、`MediaTypeTests`、`ResponseEntityTests` を移植。`fuzz/web` でパスマッチングとリクエストのパースを検証
- `spring-webmvc`: `ServletAnnotationControllerHandlerMethodTests`、`RequestMappingInfoHandlerMappingTests`、リクエスト条件のテストを移植。`difftest/run-hello.sh`（Spring Boot 4 に対する <Fact k="difftest.hello" /> ケース）。PetClinic の difftest（<Fact k="difftest.petclinic" /> ケース）
- `spring-webflux`: `WebClientIntegrationTests`、`DefaultServerResponseBuilderTests`、`RequestPredicatesTests` を移植。バックプレッシャーのテスト
- `spring-websocket`: `StompSubProtocolHandlerTests` と `OriginHandshakeInterceptorTests` を移植。SockJS のテストは適用外として記録

### メッセージング {#messaging}

| Spring モジュール | Rust クレート | 状態 | 移植済み | 動作するもの |
|---|---|---|---:|---|
| `spring-messaging` | `ultrafast-messaging` | 部分実装 | <Fact k="module.spring-messaging.passing" /> / <Fact k="module.spring-messaging.total" /> | `Message`、チャネル、コンバーター、STOMP 1.2 コーデック、シンプルブローカー、`@MessageMapping`、`SimpMessagingTemplate` |
| `spring-jms` | `ultrafast-jms` | 部分実装 | <Fact k="module.spring-jms.passing" /> / <Fact k="module.spring-jms.total" /> | AMQP 0.9.1（RabbitMQ）およびインメモリブローカー上の `MessagingTemplate`、`@JmsListener` コンテナー |

**Spring との比較方法**

- `spring-messaging`: `MessageHeaderAccessorTests`、`StompDecoderTests`、`MessageBuilderTests`、`DefaultSubscriptionRegistryTests` を移植
- `spring-jms`: `SimpleJmsHeaderMapperTests` と `JmsMessagingTemplateTests` を移植。`JMS (RabbitMQ)` ワークフローがクレートを実際のブローカーに対して実行

### テストサポート {#test-support}

| Spring モジュール | Rust クレート | 状態 | 移植済み | 動作するもの |
|---|---|---|---:|---|
| `spring-test` | `ultrafast-test` | 部分実装 | <Fact k="module.spring-test.passing" /> / <Fact k="module.spring-test.total" /> | インプロセスの MockMvc、リクエストマッチャー、テスト用 Bean のオーバーライドとコンテキストのキャッシュ、SQL フィクスチャー、ループバック HTTP クライアント |
| `spring-core-test` | `ultrafast-core-test` | 部分実装 | <Fact k="module.spring-core-test.passing" /> / <Fact k="module.spring-core-test.total" /> | テストフィクスチャーとリソースのヘルパー |

**Spring との比較方法**

- `spring-test`: `JsonPathResultMatchersTests`、`MockHttpServletRequestBuilderTests`、`ContentResultMatchersTests` を移植
- `spring-core-test`: `ResourceFilesTests` を移植

## Framework 以外 {#beyond-framework}

これらのクレートは、実際の Spring Boot アプリケーションのドロップインビルドのためのものです。台帳の行はアップストリームテストをすべて数えていますが、移植済みのものは現時点でわずかです。現在の主な裏付けは、以下の比較です。

| Spring プロジェクト | Rust クレート | 状態 | 移植済み | 動作するもの |
|---|---|---|---:|---|
| `spring-boot`, `spring-boot-autoconfigure` | `ultrafast-boot` | 部分実装 | <Fact k="module.spring-boot.passing" /> / <Fact k="module.spring-boot.total" />, <Fact k="module.spring-boot-autoconfigure.passing" /> / <Fact k="module.spring-boot-autoconfigure.total" /> | 起動時の再評価を伴うビルド時の自動構成計画、構成データとバインディング、DataSource、SQL 初期化、サーブレットサーバーのプロパティ、Jackson のオプション、キャッシュ、メッセージ、バリデーション |
| `spring-boot-actuator` | `ultrafast-actuator` | 部分実装 | <Fact k="module.spring-boot-actuator.passing" /> / <Fact k="module.spring-boot-actuator.total" /> | `health`、`info`、マッピング、公開ルール、独立した管理ポート、HTTP とプロセスのメトリクスの Prometheus スクレイプ |
| `spring-data-commons`, `spring-data-jpa` | `ultrafast-data-jpa` | 部分実装 | <Fact k="module.spring-data-jpa.passing" /> / <Fact k="module.spring-data-jpa.total" /> | 派生クエリのパース（`PartTree`）、方言ごとの SQL を出力する JPQL プランナー、未対応の文法に対するソース位置付きのエラー |
| `spring-security-*` | `ultrafast-security` | 実験的 | <Fact k="module.spring-security-web.passing" /> / <Fact k="module.spring-security-web.total" />（web） | `HttpSecurity` と `FilterChainProxy`、フォームログインと Basic ログイン、CSRF、CORS、HS256/RS256 JWT、SpEL のサブセットによる `@PreAuthorize` |
| `thymeleaf` | `ultrafast-thymeleaf` | 部分実装 | <Fact k="module.thymeleaf.passing" /> / <Fact k="module.thymeleaf.total" /> | PetClinic が使用する Standard 方言と Spring 方言のサブセット、キャッシュ、テンプレートのビルド時事前チェック |

**Spring との比較方法**

- `spring-boot`, `spring-boot-autoconfigure`: `boot_*` テスト。`tests/petclinic_postgres.rs` は、手作業で移植した PetClinic のコンテキストを、手書きのデータベース Bean なしで起動
- `spring-boot-actuator`: `InfoEndpointTests` と `MappingsEndpointTests` のケースに対する台帳エントリ（`tests/endpoints.rs`。コミット済みの `compat.json` スナップショットより後に追加）。`petclinic_diff.py` が health、info、mappings を実行中の Java PetClinic と比較
- `spring-data-commons`, `spring-data-jpa`: `tests/jpql.rs` が同じフィクスチャー（`tests/hibernate/`）でクエリ結果を Hibernate 7.4 と比較。`tests/part_tree.rs` が `PartTreeUnitTests` のケースを移植
- `spring-security-*`: 実際の Spring Boot 4.2 と Spring Security 上の Java 版の双子アプリを Rust のサンプルと比較: ログイン、セッション、アクセス拒否、CSRF、JWT
- `thymeleaf`: 手を加えていない PetClinic の 12 個のテンプレートが、Spring 7.0.11 上の Thymeleaf 3.1.7 とバイト単位で同じ結果をレンダリング（`tests/petclinic.rs`）

## ビルドツール {#tooling}

これらのクレートには Spring 側に対応するものがありません。Java を Rust に変換するためのものです。

| クレート | 役割 | 検証方法 |
|---|---|---|
| `ultrafast-javac` | OpenJDK のコンパイラーで Java 17〜25 のソースを属性解決し、クラスパスのシグネチャを読み取る | 同じ JDK の `javac`、`javap`、`jar` に対するテスト。固定された PetClinic と RealWorld を未解決参照 0 件で属性解決 |
| `ultrafast-translate` | Java のセマンティクスで HIR を Rust に lowering する。マッピングレジストリ | `tests/golden.rs` が Java のプローブをコンパイルして JVM 上で実行し、標準出力を生成された Rust と比較。`tests/adapter.rs` はマッピングされたアダプターについて同じことを行う |
| `ultrafast-cli` | `ultrafast build`、`new`、`migrate` | CLI テスト。固定された PetClinic の移行結果が `cargo check` をパスすることも含む |
| `ultrafast` | モジュールごとに cargo フィーチャーを 1 つ持つファサードクレート | ワークスペースのビルドとテスト |

</div>

<p class="uf-source">出典: <code>README.md</code> (module map), <code>crates/*/Cargo.toml</code>, <code>crates/*/README.md</code>, <code>crates/*/DESIGN.md</code>, <code>crates/*/tests/</code>, <code>compat/compat.json</code>, <code>.github/workflows/</code>.</p>
