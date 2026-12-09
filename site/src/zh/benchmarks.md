---
title: 基准测试
description: 已提交的 PetClinic 基准测试结果，以及对应的测量条件和注意事项。
---

# 基准测试 {#benchmarks}

本页只展示已提交到 [`bench/results/`](https://github.com/rlaope/spring-ultrafast/tree/main/bench/results) 中的数据。表格在构建站点时计算得出，所用的原始 JSON 与 `bench/report.py` 生成已提交汇总时使用的相同。如果本页与汇总文件不一致，以汇总文件为准。

::: danger 引用任何数字之前请先阅读
- **Rust 测试对象是手工移植版。** 下文所有标为“spring-ultrafast”的数字，测的都是 [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic)，即手工移植到 Rust 的 PetClinic，而不是由构建插件产出的二进制。<Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms 的启动时间和 <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB 的空闲内存，都是对这个移植版的测量结果。
- **starter 那一轮只在一台繁忙的主机上测了一次。** 它只有一次重复，而且每个测量阶段开始时主机都不处于空闲状态。
- **两轮测试中的吞吐量和延迟都不可靠。** 请把它们当作“在一台有噪声的机器上测过一次”的结果，而不是性能结论。
:::

## 对比对象 {#targets}

同一个应用：commit 为 `1a87d2987d` 的 [Spring PetClinic](https://github.com/spring-projects/spring-petclinic)，在以下目标上运行：

| 目标 | 运行的是什么 |
|---|---|
| Spring Boot JVM | 未修改的 Java PetClinic（Spring Boot 4.2），`java -jar`，JVM 默认参数 |
| JVM + 虚拟线程 | 同一个 jar，加上 `--spring.threads.virtual.enabled=true` |
| GraalVM native | 同一份源码，用 `./mvnw -Pnative native:compile` 构建 |
| spring-ultrafast（手工移植） | `apps/petclinic`，`cargo build --release` |
| JVM + Ultrafast starter | 未修改的 PetClinic 加上 starter 依赖和 `--enable-native-access=ALL-UNNAMED`（仅第二轮） |

手工移植版对相同请求的响应与原版一致：`difftest/petclinic/run.sh` 在 Java 和 Rust 应用之间对比 <Fact k="difftest.petclinic" /> 个请求，未发现任何差异。该测试在本地运行，未接入 CI。

## 第一轮：四个目标，三次重复 {#hand-port-run}

开始于 <Fact k="bench.hand.started" />。数值为 <Fact k="bench.hand.repeats" /> 次重复的中位数；⚠ 表示各次重复之间的离散度超过 5 %，并给出该离散度。

<BenchTable run="hand" />

测试条件：

- 主机：<Fact k="bench.hand.host" />。服务器、数据库和压测工具运行在同一台机器上。
- Rust：<Fact k="bench.hand.rustc" />，release profile，使用 Cargo 默认设置。JVM 目标：OpenJDK <Fact k="bench.hand.java" />，未设置 JVM 参数。native image 使用面向 JDK 25 的 GraalVM CE 构建，因此 JVM 目标和 native 目标使用的 JDK 不同。
- PostgreSQL 17 运行在同一台机器上，所有目标的连接池大小均为 <Fact k="bench.hand.poolSize" />。每个目标测试前都会重建数据库。
- 启动：从进程启动到 `/` 返回第一个 HTTP 200，每次重复用 `hyperfine` 跑 <Fact k="bench.hand.startupRuns" /> 次取中位数。探测本身的开销（一次进程创建、2 ms 轮询间隔）对所有目标都相同。
- 负载：`oha`，<Fact k="bench.hand.connections" /> 个连接，每次运行 <Fact k="bench.hand.durationS" /> s；在此之前每个端点先预热 <Fact k="bench.hand.warmupS" /> s，让 JIT 编译热点路径。
- Commit：spring-ultrafast <Fact k="bench.hand.commit" />，PetClinic <Fact k="bench.hand.petclinicCommit" />。
- 主机噪声：<Fact k="bench.hand.phases" /> 个测量阶段中，有 <Fact k="bench.hand.noisy" /> 个是在等待主机空闲超时后开始的。

各目标在启动时间和内存上的差距达到一个数量级甚至更多，因此尽管存在离散，对比结论依然成立；但具体数字并不精确。Rust 可执行文件内嵌了模板，`static/` 则从磁盘读取；jar 和 native image 都内嵌了静态文件。

<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-startup.svg" alt="启动到第一个 HTTP 200 的时间，3 次重复的中位数">
<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-rss-idle.svg" alt="启动后的空闲 RSS，3 次重复的中位数">

## 第二轮：加入 JVM starter {#starter-run}

开始于 <Fact k="bench.starter.started" />。**只有一次重复**：无法估计离散度，而且 <Fact k="bench.starter.phases" /> 个测量阶段中有 <Fact k="bench.starter.noisy" /> 个开始时主机并不空闲（当时有其他构建在编译）。负载测试在 <Fact k="bench.starter.warmupS" /> s 预热后持续 <Fact k="bench.starter.durationS" /> s，启动测试跑了 <Fact k="bench.starter.startupRuns" /> 次。Commit <Fact k="bench.starter.commit" />。

<BenchTable run="starter" throughput />

这一轮能说明什么、不能说明什么：

- 使用 starter 时，应用的启动和内存占用仍然与 JVM 应用相当；在这一轮中，它的启动时间和 RSS 与普通 JVM 目标处于同一量级。
- 两轮测试中，`GET /vets` 的吞吐量这一行都不是同等条件下的对比：Java PetClinic 用 `@Cacheable("vets")` 缓存了它，而手工移植版每次请求都会查询 PostgreSQL。
- 请把吞吐量各行视为一次有噪声的单次采样。在得出结论之前，请在空闲主机上重新运行 `SKIP_BUILD=1 bench/run.sh`。

## 吞吐量与延迟 {#throughput}

两份汇总还记录了 `GET /vets`（JSON）、`GET /owners?lastName=`（从数据库查询的 HTML）和 `GET /`（HTML，不访问数据库）在最大速率下的每秒请求数，以及在最大速率和固定 1000 req/s 下的 p50/p99 延迟。这些数值并不可靠：

- 两轮测试期间都有另一个构建会话在编译；
- 在三次重复的那一轮中，大多数吞吐量和延迟数值在各次重复之间的差异超过 5 %，有些甚至超过 1000 %；
- 在最大速率下，压测工具与服务器共享 CPU。

这些数据保存在已提交的汇总中（[第一轮](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-08-apple-m4-pro-14c.md)、[第二轮](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md)），包括每次重复的数值和噪声日志。至于为什么稳态吞吐量的差距比启动时间和内存小，请参见[工作原理](./how-it-works.md#performance)。

## 复现 {#reproduce}

```sh
bench/run.sh                 # builds everything, 3 repeats, about 2 h with quiet waits
SKIP_BUILD=1 bench/run.sh    # reuse target/bench and target/release builds
python3 bench/report.py bench/results/<stem>.json   # regenerate the summary and charts
```

环境要求：JDK、可访问 Maven Central、用于 native 目标的 GraalVM CE、本地 PostgreSQL、`hyperfine` 和 `oha`。该测试框架不使用 Docker，CI 也不会运行它。方法细节见 [`docs/benchmarks.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/benchmarks.md) 和 [`bench/README.md`](https://github.com/rlaope/spring-ultrafast/blob/main/bench/README.md)。

<p class="uf-source">来源：<code>bench/results/2026-12-08-apple-m4-pro-14c.{json,md}</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.{json,md}</code>, <code>docs/benchmarks.md</code>.</p>
