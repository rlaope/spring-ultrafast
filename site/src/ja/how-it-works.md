---
title: 仕組み
description: Spring Boot アプリケーションが起動時とリクエスト処理時に何を行うのか、そして spring-ultrafast がそれらの判断をどのようにビルド時へ移すのかを説明します。
---

# 仕組み {#how-it-works}

Spring Boot アプリケーションは、構造の大部分を起動中に決定します。どの Bean が存在し、どのように結び付けられ、どのメソッドにアドバイスが適用され、どの URL がどのメソッドに対応するか、といったことです。spring-ultrafast は同じ判断を同じ Spring のルールで行いますが、それをビルド時に行い、通常の Rust コードとして出力します。このページでは、その 2 つを段階ごとに比較します。

::: info このページの範囲
ここで説明するランタイムクレートとコンパイル時コンテナーは実在し、テストされています。手を加えていない Java ソースからバイナリまでの経路（ビルドプラグイン）は開発中です。このページでは、そのうち現時点で存在する部分を明記しています。
:::

## Spring が起動時に行うこと {#spring-startup}

`SpringApplication.run` が JVM 上で一般的な Boot の Web アプリケーションを起動すると、最初のリクエストを処理するまでにおおよそ次の処理が行われます。

1. **JVM の起動。** JVM はアプリケーションの jar とその依存関係からクラスをロードし、検証し、リンクします。コードはまずインタープリターで実行され、頻繁に実行されるメソッドは後から JIT がコンパイルします。
2. **自動構成。** Boot はクラスパス上の自動構成の候補を読み込み、その条件（`@ConditionalOnClass`、`@ConditionalOnMissingBean`、`@ConditionalOnProperty` など）を、クラスパス、それまでに登録された Bean 定義、`Environment` に照らして評価します。
3. **コンポーネントスキャンと依存性注入。** `@SpringBootApplication` のパッケージ配下のクラスパスをスキャンしてステレオタイプを探します。アノテーションはリフレクションで読み取られ、`BeanDefinition` が作成され、コンストラクターが選択され、依存関係が型、修飾子、`@Primary` によって解決されます。
4. **プロキシ。** Bean ポストプロセッサーが、アドバイスを必要とする Bean（`@Transactional`、`@Cacheable`、アスペクト）を、実行時に生成される JDK 動的プロキシまたは CGLIB サブクラスでラップします。
5. **Spring Data リポジトリ。** Spring Data はリポジトリインターフェースごとに起動時に実装を作成します。`findByLastNameStartingWith` のようなクエリメソッド名をパースし、JPQL クエリを準備し、それをプロキシで裏付けます。
6. **URL マッピングと Tomcat。** `RequestMappingHandlerMapping` がコントローラーのメソッドに付いた `@RequestMapping` の各種バリエーションを調べ、それぞれについて `RequestMappingInfo` を登録します。その後、組み込み Tomcat がコネクターを開きます。

その後、1 件のリクエストは複数の層を通過します。

```text
Tomcat connector thread
  → servlet filter chain
  → DispatcherServlet → HandlerMapping lookup → HandlerAdapter
  → argument resolvers → controller method invoked via reflection
  → @Transactional proxy → TransactionInterceptor
  → Spring Data repository proxy → Hibernate (JPQL → SQL, entity hydration)
  → HikariCP → JDBC driver → database
  → return value → HttpMessageConverter (Jackson) → response
```

どのステップも正しく動作し、JIT のウォームアップが済めば定常状態は高速です。コストは起動時（スキャン、リフレクション、プロキシ生成、クラスロード）とメモリ（クラスメタデータ、JIT コード、オブジェクトヘッダー、GC の余裕領域）で支払われます。

## 同じ判断をビルド時に {#build-time}

spring-ultrafast は Spring のルールを維持したまま、それをビルド中に評価します。手を加えていない Java アプリケーションに対して目標とするパイプラインは次のとおりです。

```text
src/main/java + build classpath
  │ 1. ultrafast-javac       javac attribution → typed HIR with fully qualified symbols
  ▼
typed HIR  (java.util.List#add(Object), overloads, constants, annotations)
  │ 2. ultrafast-translate   lower HIR to Rust with Java semantics
  │ 3. mapping registry      external Java symbols → Rust paths in runtime crates
  ▼
Cargo workspace (target/ultrafast/gen)
  │ 4. runtime crates        ultrafast-boot, -context, -webmvc, -data-jpa, -thymeleaf, …
  │ 5. resources             application*.yml, templates/, static/, db/** copied verbatim
  ▼
cargo build → native executable
```

1. **Java の解決。** Maven または Gradle がビルドクラスパスを提供し、`ultrafast build` を呼び出します。[`ultrafast-javac`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-javac) は OpenJDK 自身のコンパイラーを使って Java 17〜25 のソースをパースし、属性解決します。jar から `.class` のシグネチャを読み取り、すべての参照が正確なシンボルとオーバーロードを指す型付き HIR を返します。ビルドには JDK が必要ですが、生成されたバイナリは JDK を使用しません。
2. **Rust の生成。** [`ultrafast-translate`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-translate) は HIR を、Java のオブジェクトモデルを実装する Rust ソースへ変換（lowering）します。対象は同一性、継承、null、例外、ジェネリクスと型消去、ボクシング、UTF-16 としての文字列、ラムダ、内部クラス、静的初期化、enum、record です。バイトコードは実行しません。
3. **外部シンボルのマッピング。** JDK、Spring、Jakarta、その他のライブラリへの呼び出しは [マッピングレジストリ](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md) を通じてリンクされます。これは、Java のシンボルとディスクリプターをランタイムクレート内の Rust 関数に対応付ける TOML エントリです。エントリのないシンボルはビルドエラー（`UF0001`）となり、スタブになることはありません。
4. **アプリケーションの結線。** 生成されたコードは Spring ランタイムクレートの上で動作します。`ultrafast-boot` はクラスパスとビルド時のプロパティから自動構成される Bean をビルド時に選択し、プロファイルを伴う `@ConditionalOnProperty` のように実行時の環境に依存する条件については、起動時の計画として保持します。
5. **リソースはそのまま。** 設定ファイル、テンプレート、静的ファイル、メッセージバンドル、SQL スクリプトはバイト単位でそのままコピーされ、Spring Boot のセマンティクスでロードされます。

ランタイムクレート（ステップ 4）は現時点でビルドされ、テストされています。フロントエンドとトランスレーター（ステップ 1〜3）は、チェック専用モードで実際のプロジェクトに対して動作します。手を加えていないアプリケーション全体をエンドツーエンドでビルドすることは、未達成のマイルストーンです。

### コンパイル時コンテナー {#container}

フレームワークに対して直接書かれた Rust コードでは、同じ移行がすでに完了しています。コンポーネントスキャンとリフレクションが起動時に行うことを、手続き型マクロが行います。

```text
#[service] struct OrderService { repo: Arc<OrderRepository> }
        │  macro expansion (compile time)
        ▼
inventory::submit!(ComponentRegistration { name: "orderService", define })
        │  define() builds a BeanDefinition: type key, dependencies, scope, qualifiers,
        │  and a factory closure that calls the constructor with resolved Arc<..> fields
        ▼
#[application] struct App;
        │  reads the crate's module tree and fails compilation for a missing bean,
        │  an ambiguous candidate without #[primary], or a constructor cycle
        ▼
ApplicationContext::refresh()   (startup: create singletons in dependency order,
                                 run lifecycle callbacks and post-processors)
```

クラスパスのスキャンも、リフレクションによるコンストラクター呼び出しもありません。`#[transactional]` のようなアドバイスはプロキシではなくマクロによってメソッド本体に書き込まれるため、Bean のあるメソッドから同じ Bean の別のメソッドを呼び出した場合にもアドバイスが適用されます。Spring のプロキシモードでは、この自己呼び出しはアドバイスの対象外になります。詳細: [`docs/architecture.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/architecture.md)。

## 1 つの `@GetMapping` を 2 通りで {#getmapping}

[hello-web 差分テスト](https://github.com/rlaope/spring-ultrafast/tree/main/difftest) の同じエンドポイントです。このテストは両方のアプリケーションに <Fact k="difftest.hello" /> 件のリクエストを送り、レスポンスが同一であることを求めます。

<div class="uf-compare">
<div>

Java (Spring Boot)

```java
@RestController
public class HelloController {

    @GetMapping("/hello")
    public String hello(
            @RequestParam(defaultValue = "World")
            String name) {
        return "Hello, " + name + "!";
    }
}
```

</div>
<div>

Rust (spring-ultrafast ランタイム)

```rust
#[rest_controller]
pub struct HelloController;

#[rest_controller]
impl HelloController {
    #[get_mapping("/hello")]
    fn hello(
        &self,
        #[request_param(default_value = "World")]
        name: String,
    ) -> String {
        format!("Hello, {name}!")
    }
}
```

</div>
</div>

| ステップ | JVM 上の Spring | spring-ultrafast |
|---|---|---|
| コントローラーを見つける | 起動時のコンポーネントスキャンが `@RestController` をリフレクションで読み取る | `#[rest_controller]` がコンパイル時にコンポーネントを登録する |
| ルートを登録する | `RequestMappingHandlerMapping` が起動時にメソッドを調べ、`RequestMappingInfo` を構築する | マクロが `impl Controller` を生成し、その `handler_methods()` が `RequestMappingInfo` と `invoke` クロージャーを持つ `HandlerMethod` を返す |
| リクエストを照合する | `RequestMappingInfo` の条件を `compareTo` で並べ替えて使う | 同じ条件クラスと順序付けの移植（`ultrafast-webmvc`、Spring 自身のテストで検証済み） |
| `name` をバインドする | `RequestParamMethodArgumentResolver` と変換サービス | このパラメーター用に生成されたコード。デフォルト値と変換のルールは同じ |
| メソッドを呼び出す | `InvocableHandlerMethod` 経由の `Method.invoke` | 生成されたクロージャー内での直接呼び出し |
| ボディを書き込む | コンテントネゴシエーション後の `StringHttpMessageConverter` | 登録されたコーデックに対する同じネゴシエーション |

ドロップインの経路では左側の Java ソースが入力となり、トランスレーターは右側の登録処理を生成しなければなりません。このアノテーションには現時点でまだレジストリエントリがありません。コミット済みの PetClinic のチェック専用レポートでは、`org.springframework.web.bind.annotation.GetMapping` がマッピングのないシンボルに含まれています。

## 速くなる理由と、速くならない部分 {#performance}

**起動。** ネイティブバイナリは、クラスのロードや検証、クラスパスのスキャン、プロキシの生成を行いません。起動時間の大半はソケットとデータベースプールを開く処理です。手作業で移植した PetClinic は <Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms で最初の HTTP 200 を返します。JVM では <Fact k="bench.hand.rows.jvm.startup.median" ms /> ms、GraalVM ネイティブイメージでは <Fact k="bench.hand.rows.native.startup.median" ms /> ms です（3 回の試行の中央値。条件は [ベンチマーク](./benchmarks.md) を参照してください）。

**メモリ。** Rust の構造体にはオブジェクトヘッダーがなく、フィールドはインラインで格納されます。メモリは所有者がスコープを外れた時点で解放されるため、確保しておくべき GC の余裕領域もクラスメタデータ領域もありません。同じ計測で、アイドル時の RSS は Rust 移植版が <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB、JVM が <Fact k="bench.hand.rows.jvm.rssIdle.median" /> MB でした。大きなキャッシュのようにアプリケーションのデータがメモリの大半を占める場合は、この差は縮まります。

**呼び出し経路。** ディスパッチ、アドバイス、トランザクションは、プロキシやインターセプターのリストを経由するリフレクション呼び出しではなく、コンパイラーがインライン化できる通常の関数呼び出しです。JSON は、初回使用時に検出されるシリアライザーではなく、型ごとに生成された `serde` のコードで書き出されます。

**スループットの差が小さい理由。** HotSpot の JIT がウォームアップを終えると、ホットパスは最適化されたマシンコードとして実行され、一般的なリクエストの残りの時間の多くはデータベースで費やされます。そうなると、マイクロ秒単位で計測されるフレームワークのオーバーヘッドはほとんど影響しません。数値や文字列を扱うタイトなループは、C2 と Rust で同程度の速度に達します。違いはウォームアップにかかる時間であり、ピーク速度ではありません。このプロジェクトでこれまでに行ったスループット計測は負荷の高いホスト上で取得したもので、性能の主張には使用していません。

## 変換が止まる場所 {#limits}

Java プログラムの中には、実行中になって初めて構造が決まるものがあります。そのような場合、トランスレーターは推測しません。その構文をソース上の位置で拒否し、ビルドは失敗します。例:

- 実行時のクラスの生成やロード（`ClassLoader`、動的プロキシ、バイトコード生成）
- ビルドから見えない型に対する任意のリフレクション
- マッピングのない外部 API、および lowering がまだ実装していない言語構文

このような診断はすべて同じ形式で、リンクを開くと記入済みの [未対応 API の issue](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml) が開きます。

```text
UF<code> unsupported <what> at <file>:<line>
https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&...
```

コミット済みの PetClinic レポートにある実際のエントリ: `PetClinicRuntimeHints.java:36` は `java.lang.ClassLoader` を使用しており、`UF0001` として報告されています。

| コード | 発生元 | 意味 |
|---|---|---|
| `UF0001` | `ultrafast-translate` | 外部の Java の型、メソッド、フィールド、アノテーションにマッピングがない |
| `UF0002` | `ultrafast-translate` | Java の言語構文を lowering できない（例: `native` メソッド） |
| `UF0100` | `ultrafast-boot` | Boot の構成設定がサポートされていない |
| `UF0101` | `ultrafast-javac` | javac が属性解決エラーを報告した |
| `UF0102` | `ultrafast-javac` | Java の構文木をシンボルにバインドできなかった |
| `UF0103` | `ultrafast-security-macros` | `@PreAuthorize` の SpEL 式がサポート対象のサブセットの範囲外 |
| `UF0110` | `ultrafast-thymeleaf` | Thymeleaf テンプレートの構文がサポートされていない |
| `UF0200` | `ultrafast-data-jpa` | JPQL クエリがサポート対象の文法の範囲外 |
| `UF0201` | `ultrafast-data-jpa` | 派生リポジトリクエリの実行計画を立てられない |
| `UF0300` | `ultrafast-jdbc` | 初期化スクリプト内の H2 SQL 構文がサポートされていない |

この表の背後にあるルール: ビルドは、観測可能な Java と Spring の動作を保持するか、停止するかのどちらかです。黙って異なる動作をするバイナリを生成することはなく、アプリケーションの書き直しを求めることもありません。

<p class="uf-source">出典: <code>docs/architecture.md</code>, <code>docs/dropin.md</code>, <code>docs/design/java-to-rust.md</code>, <code>docs/design/mapping-registry.md</code>, <code>docs/design/boot.md</code>, <code>crates/ultrafast-webmvc/DESIGN.md</code>, <code>crates/ultrafast-web-macros/src/lib.rs</code>, <code>difftest/java/hello-web</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
