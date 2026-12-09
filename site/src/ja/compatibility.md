---
title: 互換性
description: 移植済みアップストリームテストの互換性台帳、モジュールごとの不足点のメモ、そして 30 アプリケーションのコーパスを示します。
---

# 互換性 {#compatibility}

互換性は 3 つの観点で計測しています。Rust に移植した Spring 自身のテスト（台帳）、動作が異なるか欠けている点についてのメモ（不足点メモ）、そして手を加えずに解析した実際のアプリケーション（コーパス）です。このページの数値はすべて、サイトのビルド時にリポジトリ内のファイルから読み込んでいます。

## 互換性台帳 {#ledger}

アップストリームの JUnit テストが正しさの判定基準（オラクル）です。各モジュールには台帳ファイル [`compat/mapping/<module>.toml`](https://github.com/rlaope/spring-ultrafast/tree/main/compat/mapping) があり、Spring のテストとそれを移植した Rust のテストを対応付けています。

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust   = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"
```

`cargo xtask compat` は台帳に登録されたすべてのテストを実行し、[`compat/compat.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/compat.json) を書き出します。`ported` のエントリは、`cargo test` が `ok` と報告した場合にのみパスとして数えられます。JVM でしか意味をなさないテスト（純粋なリフレクション、クラスロード、Java のシリアライズ）は、1 行の理由を添えて `not-applicable` とします。これらは別に数えられ、パスとして数えることはありません。

**総数。** 「アップストリームテスト」は、モジュールのテストソースにあるすべての `@Test`、`@ParameterizedTest`、`@TestFactory` を数えたものです（Spring Framework については `@RepeatedTest` も数えます）。対象は [`compat/totals.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/totals.json) に記録された固定のアップストリームチェックアウトで、Spring Framework `v7.0.11`、Spring Boot `3a36e91f`、Spring Security `00d5006`、Spring Data JPA `e95dca8`、Spring Data Commons `4.2.0`、Thymeleaf `d9b7d84` です。

まとめ: Spring Framework の 22 モジュール全体で、アップストリームテスト <Fact k="ledger.framework.total" /> 件のうち <Fact k="ledger.framework.passing" /> 件が移植済みでパスしています（<Fact k="ledger.framework.pct" :digits="1" />%）。失敗は <Fact k="ledger.framework.failing" /> 件、適用外は <Fact k="ledger.framework.na" /> 件です。Spring Boot、Spring Data、Spring Security、Thymeleaf の台帳の行はアップストリームテストを <Fact k="ledger.other.total" /> 件追加しており、コミット済みのスナップショットでは現時点でそのうち <Fact k="ledger.other.passing" /> 件が移植されています。

<LedgerTable />

::: info スナップショット
`compat.json` は `cargo xtask compat` で再生成されます。`cargo xtask compat --check` は、ファイルが古い場合や、マッピングされたテストが存在しない、失敗している、または無視されている場合に失敗します。このページには、ビルド時点で `main` にコミットされているスナップショットを表示しています。
:::

## 不足点メモ {#gaps}

移植の過程で、Rust クレートに欠けている動作や異なる実装になっている動作は、モジュールごとに [`docs/compat/`](https://github.com/rlaope/spring-ultrafast/tree/main/docs/compat) に記録しています。各箇条書きは、アップストリームのテスト名、Spring が検証している内容、欠けている内容を示します。表の行は、領域、またはアップストリームより少ないアサーションで移植したテストを表します。

<GapsTable />

モジュールに頼る前に、これらのメモを読んでください。移植済みの割合が高いことは、移植したテストがパスしていることを示すだけで、そのモジュールに不足点がないことを意味するわけではありません。Spring Security、Spring Data JPA、ORM、Thymeleaf については、どの部分が意図的な設計上の違いなのかもメモで説明しています（たとえば `ultrafast-orm` は SQL ファーストのマッパーであり、遅延プロキシを持つ JPA プロバイダーではありません）。

## アプリケーションコーパス {#corpus}

[`corpus/apps.toml`](https://github.com/rlaope/spring-ultrafast/blob/main/corpus/apps.toml) は、実行可能な <Fact k="corpus.total" /> 個のアップストリームプロジェクトを Git のフルコミットで固定しています。対象は、ドロップインの目標である PetClinic と RealWorld、PetClinic の REST 版、そして Spring ガイドの完成版アプリケーションです。Maven と Gradle、Java 17 と 25、Boot 3.x と 4.x、そして MVC、WebFlux、Data JPA/REST、Security、Thymeleaf、Actuator、メッセージング、キャッシュ、生成された SOAP コードをカバーしています。リポジトリにはこれらのコードを同梱していません。

`cargo xtask corpus` は固定された各コミットを取得し、手を加えていないチェックアウトを解析して、[`corpus/dashboard.md`](https://github.com/rlaope/spring-ultrafast/blob/main/corpus/dashboard.md) を再生成します。ステージは次のとおりです。

1. **Java フロントエンド**: プロジェクトの実際のコンパイルクラスパスに対して `src/main/java` を解決します。これは属性解決を計測するもので、変換を計測するものではありません。
2. **ネイティブチェック**: `ultrafast build --check-only` を、それをサポートする `ultrafast` 実行ファイルが利用できる場合に実行します。未対応のシンボルはコーパス全体で集計されます。
3. **HTTP スモーク**: ネイティブチェックをパスし、スモーク用 URL を持つアプリについて、ネイティブバイナリと Java の jar をビルドし、生のレスポンスを比較します。

現在のスナップショット: 計測したアプリ <Fact k="corpus.total" /> 件 · Java フロントエンド解決済み <Fact k="corpus.frontendResolved" /> 件 · フロントエンドエラー <Fact k="corpus.frontendError" /> 件 · ネイティブチェックのパス <Fact k="corpus.nativePassed" /> 件 · スモークの一致 <Fact k="corpus.smokeMatched" /> 件。

<CorpusTable />

コーパスランナーはアップストリームのビルドロジックを実行します。レビュー済みの固定コミットに対してのみ、デプロイ用の認証情報を持たない隔離された環境で実行してください。コマンドが成功するとレポートが書き出されますが、それはアプリケーションがパスしたことを意味しません。

<p class="uf-source">出典: <code>compat/README.md</code>, <code>compat/compat.json</code>, <code>compat/totals.json</code>, <code>docs/compat/gaps-*.md</code>, <code>corpus/README.md</code>, <code>corpus/dashboard.json</code>.</p>
