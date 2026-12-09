---
title: ultrafast CLI
description: ultrafast new、ultrafast migrate、ultrafast build --check-only について説明します。
---

# ultrafast CLI {#cli}

`ultrafast` コマンドには 3 つのサブコマンドがあります。

| コマンド | 処理内容 | 用途 |
|---|---|---|
| `ultrafast new` | 単独で動く Rust のスタータープロジェクトを生成する | ランタイム上で Rust アプリケーションを始める |
| `ultrafast migrate` | Java ソースを Rust の出発点とレビューリストに変換する | Java アプリケーションを、支援を受けながら手作業で Rust に移植する |
| `ultrafast build` | Java プロジェクトを属性解決し、lowering をチェックして Rust を生成する | アプリケーションのドロップインビルドを妨げているものを調べる |

リポジトリからインストールします（Rust 1.88 以降）。

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
```

## ultrafast new {#new}

```sh
ultrafast new hello-app
ultrafast new inventory-app --deps web,jdbc,tx
ultrafast new --help
```

- 名前は 1〜64 文字で、ASCII の小文字で始まり、その後に小文字、数字、`-`、`_` が続きます。Rust のキーワードと予約名は拒否されます。
- このコマンドは、既存のパスには空のディレクトリであっても書き込みません。
- スターターでは常に `context` と `webmvc` のフィーチャーが有効になります。`--deps` でさらに追加でき、`--help` で名前の一覧を確認できます。`jdbc` や `tx` を選択するとそれらの API が使えるようになりますが、データベースを起動したり構成したりはしません。
- プロジェクトは、固定された Git リビジョンのファサードに依存します。ローカルのチェックアウトに対してビルドするには、ワークスペースのルートではなく、ファサードクレートのディレクトリを指定します。

```sh
ultrafast new local-app --deps web,jdbc,tx \
  --ultrafast-path /path/to/spring-ultrafast/crates/ultrafast
```

## ultrafast migrate {#migrate}

```sh
ultrafast migrate /path/to/java-project --out /path/to/migrated-app
cargo check --manifest-path /path/to/migrated-app/Cargo.toml
```

入力には、Maven または Gradle のルート、`src/main`、`src/main/java`、または通常の Java ソースディレクトリを指定できます。出力は、単独で動く Rust 2024 のライブラリパッケージです。`migrate` は認識できるものを変換します。対象は、record とフィールド、JPA エンティティ、リテラルのルートを持つ MVC コントローラー、コンストラクターインジェクションを使うステレオタイプ、`@Transactional`、Spring Data のリポジトリインターフェース、一般的な Lombok アノテーション、そして `application*.properties`/`.yml` ファイル（バイト単位でそのままコピー）です。

それ以外はすべて、Java のファイル、行、元のコード片とともに `MIGRATION_TODO.md` の項目になります。移植されていないメソッドは `MigrationError::Unported` を返し、生成されたコントローラーアドバイスを登録すると HTTP 501 で応答します。`migrate` が作るのは手作業による移植の出発点であり、動作の同等性を主張するものではありません。[変換の完全な表](https://github.com/rlaope/spring-ultrafast/blob/main/docs/migrate.md#what-is-converted) に、行ごとの制限が記載されています。

::: tip migrate とビルドプラグインは別の経路です
`migrate` は、その後あなたが所有して編集する Rust ソースを生成します。ビルドプラグインは Java ソースを唯一の信頼できる情報源として残し、ビルドのたびに Rust を再生成します。
:::

## ultrafast build --check-only {#check-only}

`ultrafast build` は、Maven プラグインと Gradle プラグインが呼び出す予定のコマンドです。`--check-only` は出力の生成や Cargo の実行の前で停止します。プロジェクトの実際のコンパイルクラスパスを解決し、javac ですべてのソースを属性解決し、lowering を検証して、見つかったすべての阻害要因を報告します。

```sh
cargo build --locked -p ultrafast-cli --bin ultrafast
./target/debug/ultrafast build --java /path/to/app --check-only --report report.json
./target/debug/ultrafast build --java /path/to/app --java-release 25 --check-only
```

| オプション | 意味 |
|---|---|
| `--java <ROOT>` | `src/main/java` を含むプロジェクトのルート |
| `--check-only` | 属性解決と lowering の検証を行う。出力は書き込まず、Rust もコンパイルしない |
| `--report <FILE>` | 未対応機能の機械可読な一覧を書き出す（`--check-only` と併用） |
| `--java-release <N>` | Java のソースリリース。17〜25（デフォルトは 17） |
| `--classpath <FILE>` | 呼び出し元のビルドプラグインから渡されるクラスパスファイル。指定しない場合はプロジェクトの Maven または Gradle のラッパーを実行する |
| `--mappings <DIR>` | 信頼されたマッピングディレクトリ（複数指定可） |
| `--adapter-crate <NAME=DIR>` | 信頼されたアダプタークレートのソース（複数指定可） |
| `--main-class <CLASS>` | プロジェクトに複数ある場合のメインクラス |

`--check-only` を付けない場合は、`--out <DIR>` で生成先のワークスペースを指定します（デフォルトは `target/ultrafast/gen`）。

::: warning ラッパーが実行されます
クラスパスを解決するために、`ultrafast build` はプロジェクト自身の Maven または Gradle のラッパーを実行します。信頼できるプロジェクトに対してのみ実行してください。
:::

リポジトリには、固定された 2 つの手を加えていないアップストリームアプリケーションのチェック専用レポートが保存されています。マッピングのない外部シンボルが残っているため、どちらのコマンドも 0 以外の終了コードで終了します。

<CheckOnlyTable />

レポート内のマッピングのない各キーには、ソースの位置と記入済みの issue リンクが付いています。これらの件数が、マッピングレジストリの作業リストです。チェック専用モードでパスしただけではビルドにはなりません。生成されたワークスペースは実際のアダプターに対してコンパイルできる必要があり、さらにバイナリは差分テストで JVM と一致する必要があります。

<p class="uf-source">出典: <code>docs/getting-started.md</code>, <code>docs/migrate.md</code>, <code>crates/ultrafast-cli/src/build/mod.rs</code>, <code>crates/ultrafast-cli/src/new/mod.rs</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
