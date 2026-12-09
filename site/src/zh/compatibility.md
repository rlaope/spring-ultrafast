---
title: 兼容性
description: 已移植上游测试的兼容性台账、各模块的缺口说明，以及由 30 个应用组成的语料库。
---

# 兼容性 {#compatibility}

兼容性从三个方面衡量：移植到 Rust 的 Spring 自身测试（台账）、关于行为差异或缺失的记录（缺口说明），以及在不做修改的情况下分析的真实应用（语料库）。本页的每个数字都是在构建站点时从仓库文件中读取的。

## 兼容性台账 {#ledger}

上游的 JUnit 测试是判断正确性的基准。每个模块都有一个台账文件 [`compat/mapping/<module>.toml`](https://github.com/rlaope/spring-ultrafast/tree/main/compat/mapping)，把一个 Spring 测试映射到移植它的 Rust 测试：

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust   = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"
```

`cargo xtask compat` 运行台账中登记的所有测试，并写出 [`compat/compat.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/compat.json)。只有当 `cargo test` 报告为 `ok` 时，`ported` 条目才计为通过。只在 JVM 上才有意义的测试（纯反射、类加载、Java 序列化）标记为 `not-applicable`，并附一行原因说明；它们单独计数，绝不计为通过。

**总数。** “上游测试”统计的是模块测试源码中所有的 `@Test`、`@ParameterizedTest` 和 `@TestFactory`（Spring Framework 还包括 `@RepeatedTest`），基于 [`compat/totals.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/totals.json) 中记录的固定上游版本：Spring Framework `v7.0.11`、Spring Boot `3a36e91f`、Spring Security `00d5006`、Spring Data JPA `e95dca8`、Spring Data Commons `4.2.0`、Thymeleaf `d9b7d84`。

汇总：在 Spring Framework 的 22 个模块中，<Fact k="ledger.framework.total" /> 个上游测试里已有 <Fact k="ledger.framework.passing" /> 个移植并通过（<Fact k="ledger.framework.pct" :digits="1" />%），另有 <Fact k="ledger.framework.failing" /> 个失败，<Fact k="ledger.framework.na" /> 个标记为不适用。Spring Boot、Spring Data、Spring Security 和 Thymeleaf 的台账条目另外包含 <Fact k="ledger.other.total" /> 个上游测试，在已提交的快照中，目前已移植 <Fact k="ledger.other.passing" /> 个。

<LedgerTable />

::: info 快照
`compat.json` 由 `cargo xtask compat` 重新生成；如果它已过期，或者某个已映射的测试缺失、失败或被忽略，`cargo xtask compat --check` 就会失败。本页显示的是构建时 `main` 分支上已提交的快照。
:::

## 缺口说明 {#gaps}

在移植过程中，Rust crate 缺失或实现方式不同的行为会按模块记录在 [`docs/compat/`](https://github.com/rlaope/spring-ultrafast/tree/main/docs/compat) 中。每个条目都写明对应的上游测试、Spring 断言了什么，以及缺少什么；表格中的行描述的是功能领域，或是断言比上游少的已移植测试。

<GapsTable />

在依赖某个模块之前，请先阅读这些说明：移植比例高，只说明已移植的测试能通过，并不代表该模块没有缺口。对于 Spring Security、Spring Data JPA、ORM 和 Thymeleaf，这些说明还会解释哪些部分是有意为之的设计差异（例如，`ultrafast-orm` 是以 SQL 为先的映射器，而不是带延迟加载代理的 JPA provider）。

## 应用语料库 {#corpus}

[`corpus/apps.toml`](https://github.com/rlaope/spring-ultrafast/blob/main/corpus/apps.toml) 按完整的 Git commit 固定了 <Fact k="corpus.total" /> 个可运行的上游项目：作为 drop-in 目标的 PetClinic 和 RealWorld、一个 PetClinic REST 变体，以及若干完整的 Spring 指南应用。它们覆盖 Maven 和 Gradle、Java 17 和 25、Boot 3.x 和 4.x，以及 MVC、WebFlux、Data JPA/REST、Security、Thymeleaf、Actuator、消息、缓存和生成的 SOAP 代码。仓库不会内置（vendor）这些项目的代码。

`cargo xtask corpus` 拉取每个固定的 commit，分析未修改的检出代码，并重新生成 [`corpus/dashboard.md`](https://github.com/rlaope/spring-ultrafast/blob/main/corpus/dashboard.md)。各阶段如下：

1. **Java 前端**：基于项目真实的编译 classpath 解析 `src/main/java`。这一步衡量的是符号解析，而不是翻译。
2. **原生检查**：在有支持该功能的 `ultrafast` 可执行文件时，运行 `ultrafast build --check-only`。不支持的符号会在整个语料库范围内汇总。
3. **HTTP 冒烟测试**：对于通过原生检查且配置了冒烟 URL 的应用，分别构建原生二进制和 Java jar，并比较原始响应。

当前快照：已测量 <Fact k="corpus.total" /> 个应用 · Java 前端解析成功 <Fact k="corpus.frontendResolved" /> 个 · 前端错误 <Fact k="corpus.frontendError" /> 个 · 原生检查通过 <Fact k="corpus.nativePassed" /> 个 · 冒烟测试一致 <Fact k="corpus.smokeMatched" /> 个。

<CorpusTable />

语料库运行器会执行上游项目的构建逻辑。只应针对已审查过的固定版本运行，不要带部署凭据，并在隔离的环境中执行。命令成功只表示报告已经写出，并不代表这些应用通过了检查。

<p class="uf-source">来源：<code>compat/README.md</code>, <code>compat/compat.json</code>, <code>compat/totals.json</code>, <code>docs/compat/gaps-*.md</code>, <code>corpus/README.md</code>, <code>corpus/dashboard.json</code>.</p>
