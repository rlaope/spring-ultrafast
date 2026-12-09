---
title: コントリビュート
description: 未対応の Java API へのマッピングの追加、不足点の報告、Spring テストの互換性台帳への移植の方法を説明します。
---

# コントリビュート {#contributing}

役に立つコントリビューションとは、カバレッジの不足を埋めてその結果が Java と一致することを示すもの、または Rust ランタイムを検証するためにアップストリームの Spring テストを移植するものです。このプロジェクトは英語で書かれ、議論も英語で行われています。完全なガイドは [`CONTRIBUTING.md`](https://github.com/rlaope/spring-ultrafast/blob/main/CONTRIBUTING.md) です。

## セットアップ {#setup}

- Rust stable。バージョンは `rust-toolchain.toml` で選択されます。最小バージョンは 1.88、edition 2024 です。
- データベースのテスト用の PostgreSQL 17。テストは `DATABASE_URL` を読み取ります。
- テストを移植する場合は、追跡対象のバージョンのアップストリームソース（Spring Framework `v7.0.11`）。

プルリクエストを作成する前に、CI が実行するものを実行してください。

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 未対応 API を報告する {#report}

ビルドが `UF` 診断で停止すると、出力されたリンクから、ビルドが把握している情報を記入済みの [未対応 Java API の issue フォーム](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml) が開きます。フォームでは次の項目を入力します。

| 項目 | 例 |
|---|---|
| 完全修飾された Java シンボル | `java.util.List#add(Object)`、または言語構文 |
| ライブラリとバージョン | 依存関係の座標と正確なバージョン、または Java のバージョン |
| サンプルコード | 診断を引き起こす最小の Java の例 |
| UF 診断コード | `UF0001` |

送信する前に記入済みのテキストを確認し、秘密情報や非公開のソースを削除してください。

## マッピングを追加する {#mapping}

未知の外部シンボルがあると、ビルドは `UF0001` で停止します。サポートを追加する手順は次のとおりです。

1. **動作を確定させる。** 完全修飾されたシンボルとオーバーロード、ライブラリのバージョン、最小の再現コードを記録します。同じケースを JVM で実行するか、その動作を定義しているアップストリームのテストを見つけます。
2. **アダプターを書く。** 信頼されたランタイムクレートに Rust の関数を置きます。この関数は、文字列、配列、例外、ボクシングにトランスレーターのヒープを使用し、Java の例外を Rust の panic としてではなく、`Err(heap.throw("java.lang.…"))` として返します。
3. **登録する。** `mappings/jdk/`、`mappings/spring/`、または `mappings/libs/<library>/` の下に、シンボル、JVM ディスクリプター、Rust のパス、クレート、任意のフィーチャーを指定した TOML エントリを追加します。

```toml
version = 1

[[mapping]]
kind = "method"
symbol = "java.lang.Math#abs(int)"
descriptor = "(I)I"
static = true
rust = "adapter_fixture::abs"
crate = "adapter-fixture"
feature = "math"
```

4. **証明する。** 変換結果を JVM と比較する変換の回帰テストを、エラーパスも含めて追加します。アプリケーションの動作については HTTP 差分ケースを追加します。Spring の動作については、関連するアップストリームのテストを台帳に移植します（後述）。

ビルドを通すために、プレースホルダーのマッピングを追加したり、動作を変える呼び出しを削除したりしないでください。まだ忠実に再現できない場合は、ビルドエラーをそのまま残してください。アダプターの規約（`kind` ごとの関数シグネチャ、SAM インターフェース、アノテーション、仮想スロット）は [`docs/design/mapping-registry.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md) に規定されています。

## Spring テストを台帳に移植する {#port-test}

1. **実在するテストを選ぶ。** 参照モジュールの `src/test/java` から選びます。解決ルール、エラーケース、順序付け、エッジケースなど、動作を定義するテストを優先してください。
2. **元の名前を付ける。** `ClassName#methodName` をスネークケースにし、ダブルアンダースコアでつなげた名前にして、クレートの `tests/` ディレクトリ配下のファイルに置きます: `DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching` → `default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching`。
3. **記録する。** `compat/mapping/<spring-module>.toml` に記録します。

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"
```

4. **適用できないものを明示する。** JVM 専用のテストには `status = "not-applicable"` と 1 行の `reason` を付けます。
5. **見せかけのグリーンは禁止。** 実行をパスさせるためにテストを無視したりスキップしたりしないでください。また、カバー対象の経路で `assert!(true)`、`todo!()`、`unimplemented!()` を使わないでください。移植したテストのアサーションがアップストリームより少ない場合は、省略したアサーションを `docs/compat/gaps-<module>.md` に記録します。
6. **台帳を実行する。** `cargo xtask compat` は台帳に登録されたすべてのテストを実行して `compat/compat.json` を更新します。`cargo xtask compat --check` は、台帳と結果が一致しない場合に失敗します。

## コミット {#commits}

- [Conventional Commits](https://www.conventionalcommits.org/): `<type>(<scope>): <summary>`。例: `test(beans): port DefaultListableBeanFactoryTests autowiring cases`。
- [Developer Certificate of Origin](https://developercertificate.org/) のため、すべてのコミットに署名（`git commit -s`）してください。
- コントリビューションは Apache License, Version 2.0 の下でライセンスされます。

## このサイト {#this-site}

ドキュメントは [`site/`](https://github.com/rlaope/spring-ultrafast/tree/main/site) にあり、[VitePress](https://vitepress.dev/) でビルドしています。Spring のリファレンスドキュメントは Antora を使っており、最初は Antora を検討しました。しかし Antora には言語切り替えの機能が組み込まれていないため、4 言語に対応するには言語ごとに 1 つのサイトを用意するか、バージョンのフィールドを言語として流用する必要があります。VitePress のロケール機能なら、1 つのナビゲーションツリー、言語ごとに 1 つの検索インデックス、そして現在のページを維持したまま切り替えられる言語スイッチが得られます。英語のページは `site/src/` にあり、簡体字中国語、韓国語、日本語のページはそれを `site/src/zh/`、`site/src/ko/`、`site/src/ja/` にミラーしています。数値はページに直接書き込まず、`site/.vitepress/data/facts.data.ts` がリポジトリのデータファイルから読み込むため、どの言語でも同じ値が表示されます。英語のページを変更した場合は、同じプルリクエストで 3 つの翻訳にも反映してください。

```sh
cd site
npm ci
npm run dev          # local preview
npm run build        # production build
npm run check-links  # fails on broken internal links
```

<p class="uf-source">出典: <code>CONTRIBUTING.md</code>, <code>docs/dropin.md</code>, <code>docs/design/mapping-registry.md</code>, <code>.github/ISSUE_TEMPLATE/unsupported-api.yml</code>, <code>compat/README.md</code>.</p>
