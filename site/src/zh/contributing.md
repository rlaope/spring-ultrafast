---
title: 参与贡献
description: 为不支持的 Java API 添加映射、报告缺口，或把 Spring 测试移植进兼容性台账。
---

# 参与贡献 {#contributing}

有价值的贡献包括：填补某个覆盖缺口并证明结果与 Java 一致，或者移植一个上游 Spring 测试来检验 Rust 运行时。项目的代码和讨论都使用英文。完整指南见 [`CONTRIBUTING.md`](https://github.com/rlaope/spring-ultrafast/blob/main/CONTRIBUTING.md)。

## 环境准备 {#setup}

- Rust stable；具体版本由 `rust-toolchain.toml` 指定。最低版本为 1.88，edition 2024。
- 数据库测试需要 PostgreSQL 17。测试读取 `DATABASE_URL`。
- 移植测试时，需要对应跟踪版本的上游源码（Spring Framework `v7.0.11`）。

提交 pull request 之前，先运行 CI 会运行的检查：

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 报告不支持的 API {#report}

当构建因 `UF` 诊断而停止时，输出中的链接会打开[不支持的 Java API issue 表单](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml)，并预先填好构建已知的信息。表单要求填写：

| 字段 | 示例 |
|---|---|
| 全限定 Java 符号 | `java.util.List#add(Object)`，或相应的语言结构 |
| 库及版本 | 依赖坐标和确切版本，或 Java 版本 |
| 示例代码 | 能触发该诊断的最小 Java 示例 |
| UF 诊断代码 | `UF0001` |

提交前请检查预填的内容，删除其中的密钥和私有源码。

## 添加映射 {#mapping}

未知的外部符号会以 `UF0001` 终止构建。添加支持的步骤如下：

1. **固定行为。** 记录全限定符号及其重载、库版本，以及一个最小复现用例。在 JVM 上运行同样的用例，或者找到定义该行为的上游测试。
2. **编写适配器。** 在一个受信任的运行时 crate 中编写 Rust 函数。它使用翻译器的堆来处理字符串、数组、异常和装箱，并以 `Err(heap.throw("java.lang.…"))` 的形式返回 Java 异常，绝不使用 Rust panic。
3. **注册。** 在 `mappings/jdk/`、`mappings/spring/` 或 `mappings/libs/<library>/` 下添加一个 TOML 条目，写明符号、JVM 描述符、Rust 路径、crate 以及可选的 feature：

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

4. **证明正确。** 添加一个翻译回归测试，将翻译结果与 JVM 对比，错误路径也要覆盖。对于应用层行为，添加一个 HTTP 差分用例。对于 Spring 行为，把相关的上游测试移植进台账（见下文）。

绝不要为了让构建通过而添加占位映射，或删掉会改变行为的调用。如果暂时无法做到行为一致，就保留构建错误。适配器契约（按 `kind` 区分的函数签名、SAM 接口、注解、虚方法槽）在 [`docs/design/mapping-registry.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md) 中有详细规定。

## 把 Spring 测试移植进台账 {#port-test}

1. **挑选真实的测试**：从参考模块的 `src/test/java` 中选取。优先选择定义行为的测试：解析规则、错误情况、排序、边界情况。
2. **沿用原名。** `ClassName#methodName` 转为 snake case，中间用双下划线连接，放在 crate 的 `tests/` 目录下的某个文件中：`DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching` → `default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching`。
3. **登记**到 `compat/mapping/<spring-module>.toml`：

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"
```

4. **标记不适用的测试。** 仅适用于 JVM 的测试设为 `status = "not-applicable"`，并附上一行 `reason`。
5. **不要伪造通过。** 绝不要为了让运行通过而忽略或跳过测试，也绝不要在已覆盖的路径上使用 `assert!(true)`、`todo!()` 或 `unimplemented!()`。如果移植后的断言比上游少，请把省略的断言记录到 `docs/compat/gaps-<module>.md` 中。
6. **运行台账。** `cargo xtask compat` 运行台账中登记的所有测试并更新 `compat/compat.json`；当台账与结果不一致时，`cargo xtask compat --check` 会失败。

## 提交规范 {#commits}

- 遵循 [Conventional Commits](https://www.conventionalcommits.org/)：`<type>(<scope>): <summary>`，例如 `test(beans): port DefaultListableBeanFactoryTests autowiring cases`。
- 每个提交都要签署（`git commit -s`），以符合 [Developer Certificate of Origin](https://developercertificate.org/)。
- 贡献内容以 Apache License, Version 2.0 授权。

## 关于本站 {#this-site}

文档位于 [`site/`](https://github.com/rlaope/spring-ultrafast/tree/main/site)，使用 [VitePress](https://vitepress.dev/) 构建。Spring 参考文档使用的是 Antora，我们最初也考虑过它；但 Antora 没有内置的语言切换功能，要支持四种语言，要么每种语言各建一个站点，要么挪用版本字段来表示语言。VitePress 的 locales 则提供一棵统一的导航树、每种语言各自的搜索索引，以及停留在当前页面的语言切换。英文页面位于 `site/src/`；简体中文、韩文和日文页面分别在 `site/src/zh/`、`site/src/ko/` 和 `site/src/ja/` 中与之一一对应。数字不会直接写在页面里：它们由 `site/.vitepress/data/facts.data.ts` 从仓库的数据文件中读取，因此所有语言显示的数值都一样。修改英文页面时，应在同一个 pull request 中同步更新三种译文。

```sh
cd site
npm ci
npm run dev          # local preview
npm run build        # production build
npm run check-links  # fails on broken internal links
```

<p class="uf-source">来源：<code>CONTRIBUTING.md</code>, <code>docs/dropin.md</code>, <code>docs/design/mapping-registry.md</code>, <code>.github/ISSUE_TEMPLATE/unsupported-api.yml</code>, <code>compat/README.md</code>.</p>
