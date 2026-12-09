---
title: 概要
description: spring-ultrafast は、手を加えていない Spring Boot アプリケーションをネイティブな Rust バイナリとしてビルドします。このページでは、目標、2 つの導入方法、そして現在動作するものを説明します。
---

# 概要 {#overview}

<img class="uf-banner" src="/banner-light.svg" alt="spring-ultrafast: Spring の葉と Rust の歯車 rs バッジ">

spring-ultrafast は、既存の Spring Boot アプリケーションを Java ソースに手を加えないまま、HTTP リクエストに同じように応答するネイティブな Rust バイナリとしてビルドすることを目指しています。ビルドファイルの変更は 1 行だけです。

```diff
# Maven plugin (then mvn package)
- spring-boot-maven-plugin
+ io.github.rlaope:ultrafast-maven-plugin

# Gradle plugin ID (then ./gradlew build)
- org.springframework.boot
+ io.github.rlaope.ultrafast
```

Java ソース、`application.yml`、テンプレート、SQL スクリプトはそのまま残ります。目標は、アプリケーションを書き直すことなく Rust 並みの起動時間とメモリ使用量を実現することです。

::: warning プラグインは開発中です
上記の置き換えは目標とするビルドを示したものです。まだインストール手段ではありません。Maven プラグインと Gradle プラグインは `main` で開発中で、公開されていません。このサイトのベンチマーク値は、PetClinic を手書きで Rust に移植したものから得たもので、変換されたアプリケーションから得たものではありません。
:::

## 2 つの導入方法 {#two-ways-in}

| | JVM スターター | ビルドプラグイン |
|---|---|---|
| 変更するもの | 依存関係 `io.github.rlaope:ultrafast-spring-boot-starter` を 1 つ追加する | Boot のビルドプラグインを Ultrafast プラグインに置き換える |
| 実行されるもの | JVM 上のアプリケーション。TCP リスナーと HTTP/1 のパースは Hyper (Rust) が担当し、Spring MVC、フィルター、Jackson、データアクセスは JVM 上に残ります。 | Java ソースから生成されたネイティブ実行ファイル。実行時に JVM は不要です。 |
| 状態 | 実験的。ソースから `0.1.0-SNAPSHOT` としてビルドします。 | 開発中。`ultrafast build --check-only` は現時点で実際のプロジェクトを解析できます。 |
| 詳細 | [JVM スターター](./getting-started/jvm-starter.md) | [仕組み](./how-it-works.md)、[ultrafast CLI](./getting-started/cli.md) |

スターターは入口となるステップで、アプリケーションには手を加えずに JVM 上で Rust の HTTP エンジンを計測できます。ビルドプラグインがこのプロジェクトの目標です。

## 状態 {#status}

<div class="uf-status">
<div class="works">

#### 現在動作するもの

- **Spring Framework 7 向けの Rust ランタイム。** Framework の 22 モジュールすべてに対応するものがあります。20 モジュールは Rust による部分的な実装があり、2 モジュールはコンパイル時マクロに吸収されています。Framework のアップストリームテスト <Fact k="ledger.framework.total" /> 件のうち <Fact k="ledger.framework.passing" /> 件が移植され、パスしています（<Fact k="ledger.framework.pct" :digits="1" />%）。
- **手作業で移植した PetClinic。** [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) は <Fact k="difftest.petclinic" /> 件の HTTP 差分ケースで Java のオリジナルと一致します。このスイートはローカルで実行するもので、CI では実行していません。
- **JVM スターター（実験的）。** CI で、手を加えていない PetClinic をスターターありとなしで比較しています。
- **Java フロントエンド。** `ultrafast build --check-only` は、手を加えていない PetClinic と RealWorld のソースを未解決参照 0 件で属性解決し、まだ Rust へのマッピングがない外部シンボルをすべて一覧にします。
- **ツール。** `ultrafast new` は Rust のスタータープロジェクトを生成します。`ultrafast migrate` は Java ソースから出発点とレビューリストを作成します。

</div>
<div class="not-yet">

#### まだできないこと

- **1 行のプラグイン置き換え。** Maven プラグインと Gradle プラグインは公開されていません。
- **変換されたアプリケーション。** 手を加えていないアプリケーションをネイティブバイナリにビルドできた例はまだありません。30 アプリのコーパスでは、ネイティブチェックのパスが <Fact k="corpus.nativePassed" /> 件、HTTP スモーク比較の一致が <Fact k="corpus.smokeMatched" /> 件です。
- **エコシステムのカバレッジ。** Spring Boot、Spring Data、Spring Security、Thymeleaf にはネイティブランタイムの一部実装がありますが、台帳の行には移植済みのアップストリームテストが現時点でほとんど、またはまったくありません。
- **配布。** クレートは crates.io に公開されていません。
- **本番利用。** このプロジェクトはプレアルファ段階です。

</div>
</div>

最初の公開マイルストーンは、Maven プラグインだけを置き換えて手を加えていない Java の PetClinic をビルドし、同じ <Fact k="difftest.petclinic" /> 件の差分ケースをパスすることです。以降のマイルストーンは [ドロップインのロードマップ](https://github.com/rlaope/spring-ultrafast/blob/main/docs/dropin.md#roadmap-and-coverage) に記載されています。

## 正しさの測り方 {#correctness}

動作は、Spring についての説明ではなく、常に Spring そのものと照らし合わせて確認します。

- **アップストリームテスト。** Spring 自身の JUnit テストを元の名前のまま Rust に移植し、モジュールごとに [互換性台帳](./compatibility.md#ledger) に記録しています。JVM でしか意味をなさないテストは理由を添えて「適用外」として記録し、パスとして数えることはありません。
- **HTTP 差分テスト。** 同じリクエストを Java アプリケーションとそれに対応する Rust アプリケーションに送り、レスポンスを比較します。`difftest/run-hello.sh` は <Fact k="difftest.hello" /> 件、PetClinic のスイートは <Fact k="difftest.petclinic" /> 件のリクエストを送ります。
- **JVM ゴールデン。** トランスレーターは Java のプローブを実際の JDK でコンパイルして実行し、次に生成した Rust をコンパイルして、標準出力をバイト単位で比較します。
- **フェイルクローズ。** ビルドが保持できない構文に出会うと、`UF` 診断、ソースの位置、記入済みの issue リンクを出力してビルドを停止します。黙って異なる動作をするバイナリが生成されることはありません。[変換が止まる場所](./how-it-works.md#limits) を参照してください。

## 次に読むページ {#next}

- [仕組み](./how-it-works.md): Spring が起動時に行う処理と、ビルドがその処理をコンパイル時に移す方法。
- [モジュールマップ](./module-map.md): Spring の各モジュール、対応する Rust クレート、その裏付けとなるテスト。
- [互換性](./compatibility.md) と [ベンチマーク](./benchmarks.md): 計測された現状。
- [コントリビュート](./contributing.md): マッピングの追加、未対応 API の報告、Spring テストの移植。

<p class="uf-source">出典: <code>README.md</code>, <code>docs/dropin.md</code>, <code>compat/compat.json</code>, <code>corpus/dashboard.json</code>, <code>difftest/</code>, <code>jvm/starter/README.md</code>.</p>
