---
title: 工作原理
description: Spring Boot 应用在启动和处理请求时做了什么，以及 spring-ultrafast 如何把这些决策挪到构建期。
---

# 工作原理 {#how-it-works}

Spring Boot 应用的大部分结构是在启动过程中确定的：有哪些 Bean、Bean 之间如何装配、哪些方法需要织入通知、哪个 URL 映射到哪个方法。spring-ultrafast 依照同样的 Spring 规则做出同样的决策，只不过是在构建期完成，并把结果输出为普通的 Rust 代码。本页逐步对比这两种方式。

::: info 本页范围
这里介绍的运行时 crate 和编译期容器都已实现并经过测试。从不加修改的 Java 源码到二进制的这条路径（即构建插件）仍在开发中；本页会标明其中哪些部分目前已经存在。
:::

## Spring 在启动时做了什么 {#spring-startup}

当 `SpringApplication.run` 在 JVM 上启动一个典型的 Boot Web 应用时，在处理第一个请求之前，大致会经历以下步骤：

1. **JVM 启动。** JVM 从应用 jar 及其依赖中加载、校验并链接类。代码先在解释器中执行，之后再由 JIT 编译热点方法。
2. **自动配置。** Boot 读取 classpath 上的自动配置候选类，并根据 classpath、当前已注册的 Bean 定义以及 `Environment` 对它们的条件（`@ConditionalOnClass`、`@ConditionalOnMissingBean`、`@ConditionalOnProperty` 等）逐一求值。
3. **组件扫描与依赖注入。** 扫描 `@SpringBootApplication` 所在包下的 classpath，查找各类构造型注解。通过反射读取注解，创建 `BeanDefinition`，选定构造器，并按类型、限定符和 `@Primary` 解析依赖。
4. **代理。** Bean 后置处理器会把需要织入通知的 Bean（`@Transactional`、`@Cacheable`、切面）包装成运行时生成的 JDK 动态代理或 CGLIB 子类。
5. **Spring Data 仓库。** Spring Data 在启动时为每个仓库接口创建实现：解析 `findByLastNameStartingWith` 这类查询方法名，预先准备 JPQL 查询，并用一个代理对象承载它们。
6. **URL 映射与 Tomcat。** `RequestMappingHandlerMapping` 检查控制器方法上的各种 `@RequestMapping` 注解，为每个方法注册一个 `RequestMappingInfo`。随后内嵌的 Tomcat 打开连接器。

之后，一个请求会依次穿过好几层：

```text
Tomcat connector thread
  → servlet filter chain
  → DispatcherServlet → HandlerMapping lookup → HandlerAdapter
  → argument resolvers → controller method invoked via reflection
  → @Transactional proxy → TransactionInterceptor
  → Spring Data repository proxy → Hibernate (JPQL → SQL, entity hydration)
  → HikariCP → JDBC driver → database
  → return value → HttpMessageConverter (Jackson) → response
```

每一步都能正常工作，而且 JIT 预热之后，稳态性能也很快。代价体现在启动阶段（扫描、反射、代理生成、类加载）和内存上（类元数据、JIT 代码、对象头、GC 预留空间）。

## 在构建期做出同样的决策 {#build-time}

spring-ultrafast 保留 Spring 的规则，但在构建时对其求值。对于一个不加修改的 Java 应用，目标流水线如下：

```text
src/main/java + build classpath
  │ 1. ultrafast-javac       javac attribution → typed HIR with fully qualified symbols
  ▼
typed HIR  (java.util.List#add(Object), overloads, constants, annotations)
  │ 2. ultrafast-translate   lower HIR to Rust with Java semantics
  │ 3. mapping registry      external Java symbols → Rust paths in runtime crates
  ▼
Cargo workspace (target/ultrafast/gen)
  │ 4. runtime crates        ultrafast-boot, -context, -webmvc, -data-jpa, -thymeleaf, …
  │ 5. resources             application*.yml, templates/, static/, db/** copied verbatim
  ▼
cargo build → native executable
```

1. **解析 Java。** 由 Maven 或 Gradle 提供构建 classpath 并调用 `ultrafast build`。[`ultrafast-javac`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-javac) 驱动 OpenJDK 自带的编译器来解析 Java 17–25 源码并完成符号解析（attribution）。它从 jar 中读取 `.class` 签名，输出带类型的 HIR，其中每个引用都精确指向对应的符号和重载。构建时需要 JDK，生成的二进制运行时则不需要。
2. **生成 Rust。** [`ultrafast-translate`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-translate) 把 HIR 降级（lower）为实现 Java 对象模型的 Rust 源码，涵盖：对象同一性、继承、null、异常、泛型与类型擦除、装箱、UTF-16 字符串、lambda、内部类、静态初始化、枚举和 record。它不执行字节码。
3. **映射外部符号。** 对 JDK、Spring、Jakarta 或其他库的调用，通过[映射注册表](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md)进行链接：注册表由 TOML 条目组成，每个条目把一个 Java 符号及其描述符绑定到某个运行时 crate 中的 Rust 函数。没有条目的符号会导致构建错误（`UF0001`），绝不会生成桩代码。
4. **装配应用。** 生成的代码运行在 Spring 运行时 crate 之上。`ultrafast-boot` 在构建期根据 classpath 和构建期属性选定自动配置的 Bean；对于依赖运行时环境的条件（例如结合 profile 使用的 `@ConditionalOnProperty`），则保留一份启动计划。
5. **原样保留资源。** 配置、模板、静态文件、消息资源包和 SQL 脚本都逐字节复制，并按 Spring Boot 的语义加载。

运行时 crate（第 4 步）目前已经构建完成并经过测试；前端和翻译器（第 1–3 步）已能以 check-only 模式在真实项目上运行。把一个完整的、不加修改的应用端到端构建出来，是尚未达成的里程碑。

### 编译期容器 {#container}

对于直接基于框架编写的 Rust 代码，上述转移已经全部完成。一个过程宏承担了启动时组件扫描和反射所做的工作：

```text
#[service] struct OrderService { repo: Arc<OrderRepository> }
        │  macro expansion (compile time)
        ▼
inventory::submit!(ComponentRegistration { name: "orderService", define })
        │  define() builds a BeanDefinition: type key, dependencies, scope, qualifiers,
        │  and a factory closure that calls the constructor with resolved Arc<..> fields
        ▼
#[application] struct App;
        │  reads the crate's module tree and fails compilation for a missing bean,
        │  an ambiguous candidate without #[primary], or a constructor cycle
        ▼
ApplicationContext::refresh()   (startup: create singletons in dependency order,
                                 run lifecycle callbacks and post-processors)
```

这里没有 classpath 扫描，也没有反射式的构造器调用。`#[transactional]` 这类通知由宏直接写进方法体，而不是通过代理实现，因此同一个 Bean 内一个方法调用另一个方法时，通知同样生效；Spring 的代理模式会跳过这种自调用。详见 [`docs/architecture.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/architecture.md)。

## 同一个 `@GetMapping`，两种实现 {#getmapping}

下面这个端点取自 [hello-web 差分测试](https://github.com/rlaope/spring-ultrafast/tree/main/difftest)，该测试向两个应用各发送 <Fact k="difftest.hello" /> 个请求，要求响应完全一致：

<div class="uf-compare">
<div>

Java（Spring Boot）

```java
@RestController
public class HelloController {

    @GetMapping("/hello")
    public String hello(
            @RequestParam(defaultValue = "World")
            String name) {
        return "Hello, " + name + "!";
    }
}
```

</div>
<div>

Rust（spring-ultrafast 运行时）

```rust
#[rest_controller]
pub struct HelloController;

#[rest_controller]
impl HelloController {
    #[get_mapping("/hello")]
    fn hello(
        &self,
        #[request_param(default_value = "World")]
        name: String,
    ) -> String {
        format!("Hello, {name}!")
    }
}
```

</div>
</div>

| 步骤 | JVM 上的 Spring | spring-ultrafast |
|---|---|---|
| 找到控制器 | 启动时组件扫描通过反射读取 `@RestController` | `#[rest_controller]` 在编译期注册组件 |
| 注册路由 | `RequestMappingHandlerMapping` 在启动时检查方法并构建 `RequestMappingInfo` | 宏生成 `impl Controller`，其 `handler_methods()` 返回一个 `HandlerMethod`，内含 `RequestMappingInfo` 和一个 `invoke` 闭包 |
| 匹配请求 | `RequestMappingInfo` 的各项条件，按 `compareTo` 排序 | 移植了同样的条件类和排序规则（`ultrafast-webmvc`，用 Spring 自己的测试验证） |
| 绑定 `name` | `RequestParamMethodArgumentResolver` 加上转换服务 | 为该参数生成的代码，默认值和转换规则保持一致 |
| 调用方法 | 通过 `InvocableHandlerMethod` 执行 `Method.invoke` | 在生成的闭包中直接调用 |
| 写出响应体 | 内容协商之后由 `StringHttpMessageConverter` 写出 | 在已注册的编解码器上执行同样的协商 |

在 drop-in 路径中，左边的 Java 源码是输入，翻译器必须生成右边的注册代码。而这个注解目前在注册表中还没有条目：已提交的 PetClinic check-only 报告把 `org.springframework.web.bind.annotation.GetMapping` 列在未映射符号之中。

## 为什么更快，以及哪里并不更快 {#performance}

**启动。** 原生二进制不需要加载或校验类，不需要扫描 classpath，也不需要生成代理。它的启动时间主要花在打开 socket 和数据库连接池上。手工移植的 PetClinic 用 <Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms 返回第一个 HTTP 200，而 JVM 需要 <Fact k="bench.hand.rows.jvm.startup.median" ms /> ms，GraalVM native image 需要 <Fact k="bench.hand.rows.native.startup.median" ms /> ms（3 次重复的中位数；测试条件见[基准测试](./benchmarks.md)）。

**内存。** Rust 结构体没有对象头，字段内联存储。内存在其所有者离开作用域时即被释放，因此无需预留 GC 空间，也没有类元数据区。同一轮测试中，Rust 移植版的空闲 RSS 为 <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB，JVM 为 <Fact k="bench.hand.rows.jvm.rssIdle.median" /> MB。当应用数据占据内存的主要部分时（例如大型缓存），这个差距会缩小。

**调用路径。** 请求分发、通知和事务都是编译器可以内联的普通函数调用，而不是穿过代理和拦截器链的反射调用。JSON 由按类型生成的 `serde` 代码写出，而不是在首次使用时才去查找序列化器。

**为什么吞吐量差距较小。** HotSpot 的 JIT 预热完成后，热点路径以优化过的机器码运行，而典型请求剩下的大部分时间都花在数据库上。这时以微秒计的框架开销就影响不大了。紧凑的数值或字符串循环在 C2 和 Rust 上速度相近；差别在于预热时间，而不是峰值速度。项目迄今的吞吐量测量都是在一台繁忙的主机上进行的，不作为性能结论使用。

## 翻译的边界 {#limits}

有些 Java 程序只有在运行时才确定自己的结构。对于这类情况，翻译器不会去猜：它会在源码位置拒绝该结构，构建随之失败。例如：

- 在运行时生成或加载类（`ClassLoader`、动态代理、字节码生成）；
- 对构建期不可见的类型进行任意反射；
- 任何没有映射的外部 API，以及降级过程尚未实现的任何语言结构。

所有此类诊断的格式都相同，其中的链接会打开一个预填好的[不支持 API issue](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml)：

```text
UF<code> unsupported <what> at <file>:<line>
https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&...
```

已提交的 PetClinic 报告中的一个真实条目：`PetClinicRuntimeHints.java:36` 使用了 `java.lang.ClassLoader`，被报告为 `UF0001`。

| 代码 | 报告方 | 含义 |
|---|---|---|
| `UF0001` | `ultrafast-translate` | 某个外部 Java 类型、方法、字段或注解没有映射 |
| `UF0002` | `ultrafast-translate` | 某个 Java 语言结构无法降级（例如 `native` 方法） |
| `UF0100` | `ultrafast-boot` | 不支持某项 Boot 配置 |
| `UF0101` | `ultrafast-javac` | javac 报告了符号解析错误 |
| `UF0102` | `ultrafast-javac` | 某个 Java 语法树节点无法绑定到符号 |
| `UF0103` | `ultrafast-security-macros` | `@PreAuthorize` 的 SpEL 表达式超出了支持的子集 |
| `UF0110` | `ultrafast-thymeleaf` | 不支持某个 Thymeleaf 模板结构 |
| `UF0200` | `ultrafast-data-jpa` | JPQL 查询超出了支持的语法 |
| `UF0201` | `ultrafast-data-jpa` | 无法为某个派生仓库查询生成查询计划 |
| `UF0300` | `ultrafast-jdbc` | 初始化脚本中的某个 H2 SQL 结构不受支持 |

这张表背后的规则是：构建要么保持可观察到的 Java 和 Spring 行为，要么就停止。它绝不会产出一个行为悄悄改变的二进制，也绝不会要求你重写应用。

<p class="uf-source">来源：<code>docs/architecture.md</code>, <code>docs/dropin.md</code>, <code>docs/design/java-to-rust.md</code>, <code>docs/design/mapping-registry.md</code>, <code>docs/design/boot.md</code>, <code>crates/ultrafast-webmvc/DESIGN.md</code>, <code>crates/ultrafast-web-macros/src/lib.rs</code>, <code>difftest/java/hello-web</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
