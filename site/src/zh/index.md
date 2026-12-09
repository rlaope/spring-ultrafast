---
title: 概览
description: spring-ultrafast 将不加修改的 Spring Boot 应用构建为原生 Rust 二进制。本页说明项目目标、两种接入路径，以及目前已经可用的部分。
---

# 概览 {#overview}

<img class="uf-banner" src="/banner-light.svg" alt="spring-ultrafast：带有 Rust 齿轮 rs 徽标的 Spring 叶子">

spring-ultrafast 的目标是：把一个现有的 Spring Boot 应用在 Java 源码不做任何改动的前提下，构建成一个原生 Rust 二进制，并且对 HTTP 请求的响应与原应用一致。构建文件只需改动一行：

```diff
# Maven plugin (then mvn package)
- spring-boot-maven-plugin
+ io.github.rlaope:ultrafast-maven-plugin

# Gradle plugin ID (then ./gradlew build)
- org.springframework.boot
+ io.github.rlaope.ultrafast
```

Java 源码、`application.yml`、模板和 SQL 脚本都保持原样。目标是在不重写应用的情况下，获得 Rust 级别的启动速度和内存占用。

::: warning 插件仍在开发中
上面的替换描述的是目标构建方式，目前还不是一种可用的安装路径：Maven 和 Gradle 插件正在 `main` 分支上开发，尚未发布。本站的基准测试数据来自手工编写的 PetClinic Rust 移植版，而不是由翻译得到的应用。
:::

## 两种接入方式 {#two-ways-in}

| | JVM starter | 构建插件 |
|---|---|---|
| 需要改什么 | 添加一个依赖：`io.github.rlaope:ultrafast-spring-boot-starter` | 把 Boot 构建插件换成 Ultrafast 插件 |
| 运行的是什么 | 你的应用仍运行在 JVM 上。Hyper（Rust）接管 TCP 监听和 HTTP/1 解析；Spring MVC、过滤器、Jackson 和数据访问仍留在 JVM 上。 | 由你的 Java 源码生成的原生可执行文件，运行时不需要 JVM。 |
| 状态 | 实验性。需从源码构建，版本为 `0.1.0-SNAPSHOT`。 | 开发中。`ultrafast build --check-only` 目前已经可以分析真实项目。 |
| 延伸阅读 | [JVM starter](./getting-started/jvm-starter.md) | [工作原理](./how-it-works.md)、[ultrafast CLI](./getting-started/cli.md) |

starter 是入门的第一步：团队可以在应用本身不变、仍运行于 JVM 的情况下，先测一测 Rust HTTP 引擎的效果。构建插件才是本项目的最终目标。

## 状态 {#status}

<div class="uf-status">
<div class="works">

#### 目前可用

- **面向 Spring Framework 7 的 Rust 运行时。** Framework 的全部 22 个模块都有对应：其中 20 个有部分 Rust 实现，2 个被吸收进编译期宏。上游 Framework 测试中，已有 <Fact k="ledger.framework.passing" /> / <Fact k="ledger.framework.total" /> 个移植并通过（<Fact k="ledger.framework.pct" :digits="1" />%）。
- **手工移植的 PetClinic。** [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) 在 <Fact k="difftest.petclinic" /> 个 HTTP 差分用例上与 Java 原版行为一致。这套用例在本地运行，未接入 CI。
- **JVM starter（实验性）。** CI 会对比不加修改的 PetClinic 在使用和不使用 starter 时的表现。
- **Java 前端。** `ultrafast build --check-only` 能对不加修改的 PetClinic 和 RealWorld 源码完成符号解析（attribution），未解析引用为 0，并列出所有仍没有 Rust 映射的外部符号。
- **工具。** `ultrafast new` 生成 Rust 起步项目；`ultrafast migrate` 根据 Java 源码生成一个起点和一份待审查清单。

</div>
<div class="not-yet">

#### 尚未实现

- **一行替换插件。** Maven 和 Gradle 插件尚未发布。
- **翻译得到的应用。** 目前还没有任何未经修改的应用被构建成原生二进制。在 30 个应用组成的语料库中，已有 <Fact k="corpus.nativePassed" /> 个原生检查通过，<Fact k="corpus.smokeMatched" /> 个 HTTP 冒烟对比结果一致。
- **生态覆盖。** Spring Boot、Spring Data、Spring Security 和 Thymeleaf 已有原生运行时切片，但它们在台账中的条目目前只移植了很少的上游测试，甚至一个都没有。
- **分发。** 各 crate 尚未发布到 crates.io。
- **生产使用。** 项目处于 pre-alpha 阶段。

</div>
</div>

第一个公开里程碑是：不加修改的 Java PetClinic 仅替换 Maven 插件即可构建，并通过同样的 <Fact k="difftest.petclinic" /> 个差分用例。后续里程碑见 [drop-in 路线图](https://github.com/rlaope/spring-ultrafast/blob/main/docs/dropin.md#roadmap-and-coverage)。

## 如何衡量正确性 {#correctness}

行为始终以 Spring 本身为准来检验，而不是以对它的描述为准：

- **上游测试。** Spring 自己的 JUnit 测试以原名移植到 Rust，并按模块记录在[兼容性台账](./compatibility.md#ledger)中。只在 JVM 上才有意义的测试会标记为不适用并注明原因，绝不计为通过。
- **HTTP 差分测试。** 相同的请求同时发给 Java 应用和对应的 Rust 应用，再比较两边的响应。`difftest/run-hello.sh` 发送 <Fact k="difftest.hello" /> 个请求；PetClinic 套件发送 <Fact k="difftest.petclinic" /> 个。
- **JVM 基准输出（golden）。** 翻译器用真实的 JDK 编译并运行 Java 探针程序，再编译生成的 Rust 代码，逐字节比较两者的 stdout。
- **失败即关闭（fail closed）。** 对于构建无法保持语义的结构，构建会以 `UF` 诊断终止，并给出源码位置和一个预填好的 issue 链接。绝不会产出一个行为悄悄发生变化的二进制。参见[翻译的边界](./how-it-works.md#limits)。

## 接下来读什么 {#next}

- [工作原理](./how-it-works.md)：Spring 在启动时做了什么，以及构建过程如何把这些工作挪到编译期。
- [模块对照](./module-map.md)：每个 Spring 模块、对应的 Rust crate，以及背后的测试。
- [兼容性](./compatibility.md) 和 [基准测试](./benchmarks.md)：实测得到的现状。
- [参与贡献](./contributing.md)：添加映射、报告不支持的 API、移植 Spring 测试。

<p class="uf-source">来源：<code>README.md</code>, <code>docs/dropin.md</code>, <code>compat/compat.json</code>, <code>corpus/dashboard.json</code>, <code>difftest/</code>, <code>jvm/starter/README.md</code>.</p>
