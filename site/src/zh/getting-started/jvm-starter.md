---
title: JVM Starter
description: 只需为现有的 Spring Boot MVC 应用添加一个依赖，即可由 Hyper（Rust）处理 HTTP，而应用本身仍运行在 JVM 上。
---

# JVM Starter {#jvm-starter}

starter 是入门的第一步。应用保持原样，继续运行在 JVM 上，变的只有 HTTP 引擎：由 Hyper（Rust）接管对外的 TCP 监听、HTTP/1 请求解析、keep-alive 和响应分帧。一个 Tomcat `ProtocolHandler` 通过 Java 的 Foreign Function & Memory API 调用这个 Rust 库，并把每个解析好的请求交换交给 Tomcat 的 Coyote 适配器。Servlet 上下文、Spring MVC、过滤器、会话、错误页、Jackson 和数据访问都仍然留在 JVM 上。中间没有 HTTP 代理，也没有第二个监听器。

::: warning 实验性
starter 是一个用于评估该方案的试验性原型（spike）。请勿将其用作生产环境的连接器。它与构建插件这一目标是相互独立的：应用仍然需要 JVM。
:::

## 环境要求 {#requirements}

- 运行在 Tomcat 上的 Spring Boot 4.2 MVC 应用（适配器面向 Boot 4.2 及其依赖的 Tomcat 11.0.27）。
- 运行应用需要 JDK 22 或更高版本（已在 JDK 26 上测试）。
- macOS 或 Linux。请在将要运行 starter 的操作系统和架构上构建它；Maven 构建会编译并打包原生库。使用生成的 jar 的应用不需要安装 Rust。

## 安装 {#install}

starter 尚未发布到 Maven Central。请从检出的代码构建并安装快照版本：

```sh
git clone https://github.com/rlaope/spring-ultrafast.git
cd spring-ultrafast
jvm/starter/mvnw -f jvm/starter/pom.xml install
```

## 使用 {#use}

给应用添加一个依赖即可。Spring Boot Maven 插件和 Java 源码都保持不变。

```xml
<dependency>
  <groupId>io.github.rlaope</groupId>
  <artifactId>ultrafast-spring-boot-starter</artifactId>
  <version>0.1.0-SNAPSHOT</version>
</dependency>
```

启动打包好的 jar 时，授予 FFM 访问权限：

```sh
java --enable-native-access=ALL-UNNAMED -jar app.jar
```

日志中出现 `Ultrafast Hyper HTTP/1 listener started` 即表示连接器已生效。如果缺少原生库，启动会失败；不会回退到 Tomcat 的 Java 传输层。

## 限制 {#limits}

- 桥接层是同步的，会缓冲完整的请求体和响应体（请求帧上限 10 MiB，响应帧上限 16 MiB）。
- TLS、HTTP/2、HTTP 压缩、额外的连接器以及自定义传输协议会在启动时被拒绝。
- 不支持 Servlet 异步和非阻塞 I/O、协议升级、trailer 以及流式传输。
- Hyper 和 Tomcat 的传输层限制以及协议层面的错误响应并不能互换。
- JSON 仍由 Jackson 生成；starter 不会替换它。

## 用 PetClinic 验证 {#verify}

`jvm/starter/difftest-petclinic.sh` 运行 PetClinic 差分测试套件：一边是标准应用，另一边是加上 starter 的同一个应用。它会检查复制过来的 `src/` 是否仍与参考版本一致，以及右侧的日志中是否包含 Hyper 监听器那一行。`JVM starter` CI 工作流会在 Linux 上基于 PostgreSQL 17 运行它。

```sh
export JAVA_HOME=/path/to/jdk-26
export PETCLINIC_REF=/path/to/spring-petclinic   # pinned revision 1a87d2987d
export DATABASE_URL=postgresql://user:password@127.0.0.1:5432/postgres
bash jvm/starter/difftest-petclinic.sh
```

`DATABASE_URL` 必须指向一个可随时丢弃的 PostgreSQL 17 实例，且使用的角色要有创建和删除数据库的权限；测试套件会重建 `uf_petclinic_java` 和 `uf_petclinic_rust`。

关于它对启动时间、内存和吞吐量的实测影响，请参见[基准测试页面中的 starter 那一轮](../benchmarks.md#starter-run)。那只是一次有噪声的单次测试。

<p class="uf-source">来源：<code>jvm/starter/README.md</code>, <code>jvm/starter/pom.xml</code>, <code>.github/workflows/starter.yml</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md</code>.</p>
