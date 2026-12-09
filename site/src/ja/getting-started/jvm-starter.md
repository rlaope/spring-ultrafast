---
title: JVM スターター
description: 既存の Spring Boot MVC アプリケーションに依存関係を 1 つ追加するだけで、アプリケーションを JVM 上に残したまま Hyper (Rust) で HTTP を処理します。
---

# JVM スターター {#jvm-starter}

スターターは入口となるステップです。アプリケーションは手を加えられないまま JVM 上で動き続けます。変わるのは HTTP エンジンだけです。公開される TCP リスナー、HTTP/1 リクエストのパース、keep-alive、レスポンスのフレーミングは Hyper (Rust) が担当します。Tomcat の `ProtocolHandler` が Java の Foreign Function & Memory API を通じて Rust ライブラリを呼び出し、パース済みの各リクエスト/レスポンスのやり取りを Tomcat の Coyote アダプターに渡します。サーブレットコンテキスト、Spring MVC、フィルター、セッション、エラーページ、Jackson、データアクセスは JVM 上に残ります。HTTP プロキシも 2 つ目のリスナーもありません。

::: warning 実験的
スターターは、このアプローチを計測するためのスパイクです。本番用のコネクターとして使用しないでください。これはビルドプラグインという目標とは別のもので、アプリケーションには引き続き JVM が必要です。
:::

## 要件 {#requirements}

- Tomcat 上で動作する Spring Boot 4.2 の MVC アプリケーション（アダプターは Boot 4.2 と、その依存関係である Tomcat 11.0.27 を対象としています）。
- アプリケーションの実行には JDK 22 以降（JDK 26 でテスト済み）。
- macOS または Linux。スターターは、それを実行するのと同じオペレーティングシステムとアーキテクチャでビルドしてください。Maven のビルドがネイティブライブラリをコンパイルしてパッケージングします。生成された jar を使うアプリケーションには Rust は不要です。

## インストール {#install}

スターターは Maven Central に公開されていません。チェックアウトからスナップショットをビルドしてインストールします。

```sh
git clone https://github.com/rlaope/spring-ultrafast.git
cd spring-ultrafast
jvm/starter/mvnw -f jvm/starter/pom.xml install
```

## 使い方 {#use}

アプリケーションに依存関係を 1 つ追加します。Spring Boot Maven プラグインと Java ソースはそのままにしておきます。

```xml
<dependency>
  <groupId>io.github.rlaope</groupId>
  <artifactId>ultrafast-spring-boot-starter</artifactId>
  <version>0.1.0-SNAPSHOT</version>
</dependency>
```

パッケージ化した jar を起動するときに、FFM へのアクセスを許可します。

```sh
java --enable-native-access=ALL-UNNAMED -jar app.jar
```

ログに `Ultrafast Hyper HTTP/1 listener started` という行が出力されれば、コネクターが有効になっています。ネイティブライブラリが見つからない場合は起動に失敗します。Tomcat の Java トランスポートへのフォールバックはありません。

## 制限事項 {#limits}

- ブリッジは同期的で、リクエストとレスポンスのボディ全体をバッファリングします（リクエストは 10 MiB、レスポンスのフレームは 16 MiB が上限）。
- TLS、HTTP/2、HTTP 圧縮、追加のコネクター、独自のトランスポートプロトコルは起動時に拒否されます。
- サーブレットの非同期処理とノンブロッキング I/O、プロトコルのアップグレード、トレーラー、ストリーミングはサポートされていません。
- Hyper と Tomcat のトランスポートの制限値や、ワイヤーレベルのエラーレスポンスは互換ではありません。
- JSON は引き続き Jackson が生成します。スターターは Jackson を置き換えません。

## PetClinic で検証する {#verify}

`jvm/starter/difftest-petclinic.sh` は、一方に標準のアプリケーション、もう一方に同じアプリケーションとスターターを置いて、PetClinic の差分スイートを実行します。コピーした `src/` が参照元と一致していること、そして右側のログに Hyper リスナーの行が含まれていることを確認します。`JVM starter` CI ワークフローは、これを Linux 上で PostgreSQL 17 に対して実行します。

```sh
export JAVA_HOME=/path/to/jdk-26
export PETCLINIC_REF=/path/to/spring-petclinic   # pinned revision 1a87d2987d
export DATABASE_URL=postgresql://user:password@127.0.0.1:5432/postgres
bash jvm/starter/difftest-petclinic.sh
```

`DATABASE_URL` は、データベースの作成と削除ができるロールを持つ、使い捨ての PostgreSQL 17 インスタンスを指している必要があります。スイートは `uf_petclinic_java` と `uf_petclinic_rust` を作り直します。

起動時間、メモリ、スループットへの影響の計測結果は、[ベンチマークページのスターター計測](../benchmarks.md#starter-run) を参照してください。これはノイズの多い 1 回だけの計測です。

<p class="uf-source">出典: <code>jvm/starter/README.md</code>, <code>jvm/starter/pom.xml</code>, <code>.github/workflows/starter.yml</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md</code>.</p>
