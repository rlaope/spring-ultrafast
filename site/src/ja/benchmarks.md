---
title: ベンチマーク
description: コミット済みの PetClinic ベンチマーク結果を、計測条件と注意事項とともに示します。
---

# ベンチマーク {#benchmarks}

このページには [`bench/results/`](https://github.com/rlaope/spring-ultrafast/tree/main/bench/results) にコミットされた数値だけを表示します。表は、`bench/report.py` がコミット済みのサマリーに使用するのと同じ生の JSON から、サイトのビルド時に計算されます。このページとサマリーが食い違う場合は、サマリーが正となります。

::: danger 数値を引用する前にお読みください
- **Rust 側の計測対象は手書きの移植版です。** 以下の「spring-ultrafast」の数値はすべて、PetClinic を手作業で Rust に移植した [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) を計測したもので、ビルドプラグインが生成したバイナリではありません。起動時間 <Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms とアイドル時のメモリ <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB は、この移植版の計測値です。
- **スターターの計測は、負荷の高いホストで 1 回だけ行ったものです。** 試行は 1 回だけで、すべての計測フェーズが静かではないホスト上で開始されました。
- **スループットとレイテンシは、どちらの計測でも信頼できません。** 性能の主張としてではなく、「ノイズの多いマシンで 1 回計測した値」として扱ってください。
:::

## 比較対象 {#targets}

同じアプリケーション、コミット `1a87d2987d` の [Spring PetClinic](https://github.com/spring-projects/spring-petclinic) を、次のターゲットで比較します。

| ターゲット | 実行されるもの |
|---|---|
| Spring Boot JVM | 手を加えていない Java の PetClinic（Spring Boot 4.2）、`java -jar`、JVM のデフォルト設定 |
| JVM + 仮想スレッド | 同じ jar を `--spring.threads.virtual.enabled=true` 付きで実行 |
| GraalVM ネイティブ | 同じソースを `./mvnw -Pnative native:compile` でビルド |
| spring-ultrafast（手作業の移植） | `apps/petclinic`、`cargo build --release` |
| JVM + Ultrafast スターター | 手を加えていない PetClinic にスターターの依存関係と `--enable-native-access=ALL-UNNAMED` を追加（2 回目の計測のみ） |

手作業の移植版は同じリクエストに同じように応答します。`difftest/petclinic/run.sh` は Java と Rust のアプリケーション間で <Fact k="difftest.petclinic" /> 件のリクエストを比較し、差異がないことを報告します。これはローカルで実行するもので、CI では実行していません。

## 計測 1: 4 ターゲット、3 回の試行 {#hand-port-run}

開始日時 <Fact k="bench.hand.started" />。値は <Fact k="bench.hand.repeats" /> 回の試行の中央値です。⚠ は試行間のばらつきが 5 % を超えたことを示し、そのばらつきを併記しています。

<BenchTable run="hand" />

条件:

- ホスト: <Fact k="bench.hand.host" />。サーバー、データベース、負荷生成ツールは同じマシン上で動作。
- Rust: <Fact k="bench.hand.rustc" />、Cargo のデフォルト設定の release プロファイル。JVM ターゲット: OpenJDK <Fact k="bench.hand.java" />、JVM フラグなし。ネイティブイメージは GraalVM CE for JDK 25 でビルドしているため、JVM ターゲットとネイティブターゲットでは使用する JDK が異なります。
- 同じマシン上の PostgreSQL 17。コネクションプールのサイズはすべてのターゲットで <Fact k="bench.hand.poolSize" />。ターゲットごとにデータベースを新規作成。
- 起動時間: プロセスの開始から `/` で最初の HTTP 200 が返るまで。試行ごとに <Fact k="bench.hand.startupRuns" /> 回実行した `hyperfine` の中央値。プローブ自体のオーバーヘッド（プロセスの起動、2 ms 間隔のポーリング）はすべてのターゲットで同じです。
- 負荷: `oha` で <Fact k="bench.hand.connections" /> コネクション、1 回あたり <Fact k="bench.hand.durationS" /> 秒。その前に、JIT がホットパスをコンパイルできるようエンドポイントごとに <Fact k="bench.hand.warmupS" /> 秒のウォームアップを実施。
- コミット: spring-ultrafast <Fact k="bench.hand.commit" />、PetClinic <Fact k="bench.hand.petclinicCommit" />。
- ホストのノイズ: <Fact k="bench.hand.phases" /> 個の計測フェーズのうち <Fact k="bench.hand.noisy" /> 個は、ホストが静かになるのを待つ処理がタイムアウトした後に開始されました。

起動時間とメモリの値はターゲット間で 1 桁以上異なるため、ばらつきがあっても比較の結論は変わりません。ただし、細かな数字そのものは確かではありません。Rust の実行ファイルはテンプレートを埋め込み、`static/` はディスクから配信します。jar とネイティブイメージは静的ファイルを埋め込んでいます。

<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-startup.svg" alt="最初の HTTP 200 までの起動時間（3 回の試行の中央値）">
<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-rss-idle.svg" alt="起動後のアイドル時 RSS（3 回の試行の中央値）">

## 計測 2: JVM スターターあり {#starter-run}

開始日時 <Fact k="bench.starter.started" />。**試行は 1 回**のため、ばらつきは推定できません。また、<Fact k="bench.starter.phases" /> 個の計測フェーズのうち <Fact k="bench.starter.noisy" /> 個は、静かではないホスト上で開始されました（他のビルドがコンパイル中でした）。負荷の実行は <Fact k="bench.starter.warmupS" /> 秒のウォームアップ後に <Fact k="bench.starter.durationS" /> 秒間行い、起動時間の計測は <Fact k="bench.starter.startupRuns" /> 回実行しました。コミット <Fact k="bench.starter.commit" />。

<BenchTable run="starter" throughput />

この計測からわかること、わからないこと:

- スターターを使っても、アプリケーションは JVM アプリケーションと同じように起動し、メモリを保持します。この計測では、起動時間と RSS は通常の JVM ターゲットと同じ範囲でした。
- `GET /vets` のスループットの行は、どちらの計測でも同条件の比較になっていません。Java の PetClinic は `@Cacheable("vets")` でキャッシュしますが、手作業の移植版はリクエストごとに PostgreSQL に問い合わせます。
- スループットの行は、ノイズの多い 1 回のサンプルとして扱ってください。結論を出す前に、アイドル状態のホストで `SKIP_BUILD=1 bench/run.sh` を再実行してください。

## スループットとレイテンシ {#throughput}

どちらのサマリーにも、`GET /vets`（JSON）、`GET /owners?lastName=`（データベースからの HTML）、`GET /`（HTML、データベースなし）について、最大レートでの 1 秒あたりのリクエスト数と、最大レートおよび固定の 1000 req/s における p50/p99 レイテンシが記録されています。これらの値は信頼できません。

- どちらの計測中も、別のビルドセッションがコンパイルを行っていました。
- 3 回試行の計測では、スループットとレイテンシの値の大半が試行間で 5 % 以上、一部は 1000 % 以上ばらついています。
- 最大レートでは、負荷生成ツールがサーバーと CPU を共有しています。

これらの値は、試行ごとの値とノイズのログとともに、コミット済みのサマリー（[計測 1](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-08-apple-m4-pro-14c.md)、[計測 2](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md)）に記載されています。定常状態のスループットの差が起動時間やメモリほど大きくない理由については、[仕組み](./how-it-works.md#performance) を参照してください。

## 再現方法 {#reproduce}

```sh
bench/run.sh                 # builds everything, 3 repeats, about 2 h with quiet waits
SKIP_BUILD=1 bench/run.sh    # reuse target/bench and target/release builds
python3 bench/report.py bench/results/<stem>.json   # regenerate the summary and charts
```

必要なもの: JDK、Maven Central へのアクセス、ネイティブターゲット用の GraalVM CE、ローカルの PostgreSQL、`hyperfine` と `oha`。このハーネスは Docker を使用せず、CI でも実行していません。手法の詳細: [`docs/benchmarks.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/benchmarks.md) と [`bench/README.md`](https://github.com/rlaope/spring-ultrafast/blob/main/bench/README.md)。

<p class="uf-source">出典: <code>bench/results/2026-12-08-apple-m4-pro-14c.{json,md}</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.{json,md}</code>, <code>docs/benchmarks.md</code>.</p>
