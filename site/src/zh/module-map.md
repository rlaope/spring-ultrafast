---
title: 模块对照
description: 每个 Spring 模块、替代它的 Rust crate、当前状态，以及将其与 Spring 对比的测试。
---

# 模块对照 {#module-map}

每个 Spring 模块要么对应一个 Rust crate，要么因为其职责转移到了构建期而被吸收进编译期宏。门面 crate `ultrafast` 通过同名的简短 cargo feature（`web`、`webmvc`、`tx`、`jdbc` 等）重新导出这些 crate。

本页使用的状态：

- **部分实现**：crate 可以工作，有测试和示例，已知的缺口列在 `docs/compat/` 中。目前还没有哪个模块通过了 Spring 全部适用的测试。
- **已吸收**：该模块的职责在编译期完成，因此没有运行时 crate。
- **实验性**：已有原生运行时适配器，但该模块的、不加修改的 Java 配置尚未被翻译。

“已移植”一列表示已移植到 Rust 并通过的上游测试所占的比例。数据来自 [`compat/compat.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/compat.json)；计数规则见[兼容性](./compatibility.md#ledger)。

<div class="uf-modules">

## Spring Framework {#framework}

### 核心容器 {#core-container}

| Spring 模块 | Rust crate | 状态 | 已移植 | 已支持的功能 |
|---|---|---|---:|---|
| `spring-core` | `ultrafast-core` | 部分实现 | <Fact k="module.spring-core.passing" /> / <Fact k="module.spring-core.total" /> | 类型键、`OrderComparator`、`ConversionService`、资源、`Environment`、属性源、占位符、profile |
| `spring-beans` | `ultrafast-beans` | 部分实现 | <Fact k="module.spring-beans.passing" /> / <Fact k="module.spring-beans.total" /> | `DefaultListableBeanFactory`：primary/fallback/priority 解析、作用域、别名、生命周期、后置处理器、`ObjectProvider` |
| `spring-context` | `ultrafast-context` + `ultrafast-macros` | 部分实现 | <Fact k="module.spring-context.passing" /> / <Fact k="module.spring-context.total" /> | `ApplicationContext`、构造型注解、`@Configuration`/`@Bean`、`@Value`、`@Profile`、`@ConfigurationProperties`、事件、`SmartLifecycle`、编译期依赖图检查 |
| `spring-context-indexer` | 吸收进 `ultrafast-macros` | 已吸收 | <Fact k="module.spring-context-indexer.passing" /> / <Fact k="module.spring-context-indexer.total" /> | 注册在构建期完成，因此无需生成索引 |
| `spring-context-support` | `ultrafast-context-support` | 部分实现 | <Fact k="module.spring-context-support.passing" /> / <Fact k="module.spring-context-support.total" /> | 基于 moka 的 `@Cacheable`/`@CachePut`/`@CacheEvict`、`@Scheduled`（固定频率、固定延迟、cron）、`@Async`、SMTP 邮件 |
| `spring-expression` | `ultrafast-expression` | 部分实现 | <Fact k="module.spring-expression.passing" /> / <Fact k="module.spring-expression.total" /> | SpEL 解析器和求值器：运算符、选择与投影、模板，以及通过注册表实现的 `T(..)` 和 `@bean` |
| `spring-instrument` | 吸收进属性宏 | 已吸收 | <Fact k="module.spring-instrument.passing" /> / <Fact k="module.spring-instrument.total" /> | 没有 JVM agent，也没有加载期织入；由宏在编译期完成织入 |

**与 Spring 对比的依据**

- `spring-core`：移植的上游测试，例如 `DefaultConversionServiceTests`、`StandardEnvironmentTests`、`ProfilesTests` 和 `PropertySourcesPropertyResolverTests`
- `spring-beans`：移植的 `DefaultListableBeanFactoryTests`、`AutowiredAnnotationBeanPostProcessorTests` 和 `CustomEditorTests`
- `spring-context`：移植的 `ConfigurationClassPostProcessorTests`、`GenericApplicationContextTests` 和 `AnnotationConfigApplicationContextTests`；`crates/ultrafast-macros/tests/ui/` 中的 `trybuild` 编译失败测试固定了缺少 Bean、Bean 不唯一和循环依赖时的报错
- `spring-context-support`：移植的 `CronExpressionTests`、`TransactionAwareCacheDecoratorTests` 以及缓存管理器测试
- `spring-expression`：移植的 `ParsingTests`、`SpelDocumentationTests` 和 `OperatorTests`

### AOP 与事务 {#aop-tx}

| Spring 模块 | Rust crate | 状态 | 已移植 | 已支持的功能 |
|---|---|---|---:|---|
| `spring-aop` | `ultrafast-aop` | 部分实现 | <Fact k="module.spring-aop.passing" /> / <Fact k="module.spring-aop.total" /> | 支持 before/after/around 通知的 `#[aspect]`、AspectJ 风格的切点、编译期织入（仅限同一 crate 内的切面） |
| `spring-aspects` | `ultrafast-aspects` | 部分实现 | <Fact k="module.spring-aspects.passing" /> / <Fact k="module.spring-aspects.total" /> | `AnnotationTransactionAspect`（`#[transactional]` 织入） |
| `spring-tx` | `ultrafast-tx` | 部分实现 | <Fact k="module.spring-tx.passing" /> / <Fact k="module.spring-tx.total" /> | `PlatformTransactionManager` 引擎、全部 7 种传播行为、回滚规则、`TransactionTemplate`、事务同步；事务状态保存在 tokio task-local 中 |

**与 Spring 对比的依据**

- `spring-aop`：移植的 `AspectJExpressionPointcutTests`、`MethodMatchersTests`，以及 `CglibAopProxyKotlinTests` 和 `JdkDynamicAopProxyKotlinTests` 中的代理行为用例
- `spring-aspects`：移植的 `TransactionAspectTests`
- `spring-tx`：移植的 `AbstractTransactionAspectTests`、`TransactionSupportTests` 及其响应式版本

### 数据访问 {#data-access}

| Spring 模块 | Rust crate | 状态 | 已移植 | 已支持的功能 |
|---|---|---|---:|---|
| `spring-jdbc` | `ultrafast-jdbc` | 部分实现 | <Fact k="module.spring-jdbc.passing" /> / <Fact k="module.spring-jdbc.total" /> | `JdbcTemplate`、`NamedParameterJdbcTemplate`、`SimpleJdbcInsert`、`DataSourceTransactionManager`、SQLSTATE 转换；支持 PostgreSQL、MySQL、MariaDB；H2 初始化脚本编译为 SQLite 执行 |
| `spring-r2dbc` | `ultrafast-r2dbc` | 部分实现 | <Fact k="module.spring-r2dbc.passing" /> / <Fact k="module.spring-r2dbc.total" /> | `DatabaseClient`、绑定标记、命名参数、`R2dbcTransactionManager` |
| `spring-orm` | `ultrafast-orm` | 部分实现 | <Fact k="module.spring-orm.passing" /> / <Fact k="module.spring-orm.total" /> | 实体和仓库宏、CRUD、派生查询与命名查询、分页、显式的关联加载；没有 JPA provider，也没有延迟加载代理 |
| `spring-oxm` | `ultrafast-oxm` | 部分实现 | <Fact k="module.spring-oxm.passing" /> / <Fact k="module.spring-oxm.total" /> | 基于 serde 和 quick-xml 的 `Marshaller`/`Unmarshaller`、`application/xml` 编解码器 |

**与 Spring 对比的依据**

- `spring-jdbc`：移植的 `JdbcTemplateTests`、`JdbcTemplateQueryTests` 和 `DataSourceTransactionManagerTests`；`Database CI` 工作流在 PostgreSQL 17、MySQL 8.4 和 MariaDB 11.4 上运行这些测试套件，并将 PetClinic 的数据行与真实的 H2 对比
- `spring-r2dbc`：移植的 `NamedParameterUtilsTests`、`DefaultDatabaseClientTests` 以及绑定标记测试；数据库集成测试
- `spring-orm`：移植的 `JpaTransactionManagerTests` 和 `AbstractContainerEntityManagerFactoryIntegrationTests` 用例，运行在 PostgreSQL 上；PetClinic 的各个仓库
- `spring-oxm`：移植的 `XStreamMarshallerTests` 和 `Jaxb2MarshallerTests` 用例

### Web {#web}

| Spring 模块 | Rust crate | 状态 | 已移植 | 已支持的功能 |
|---|---|---|---:|---|
| `spring-web` | `ultrafast-web` | 部分实现 | <Fact k="module.spring-web.passing" /> / <Fact k="module.spring-web.total" /> | HTTP 模型、`MediaType` 协商、`PathPattern`、编解码器、CORS、`UriComponentsBuilder`、`RestClient` |
| `spring-webmvc` | `ultrafast-webmvc` + `ultrafast-web-macros` | 部分实现 | <Fact k="module.spring-webmvc.passing" /> / <Fact k="module.spring-webmvc.total" /> | 基于 hyper 的 `DispatcherServlet` 处理流程、`@RestController`、参数解析器、校验、`@ExceptionHandler`/`@ControllerAdvice`、拦截器、视图解析器 |
| `spring-webflux` | `ultrafast-webflux` | 部分实现 | <Fact k="module.spring-webflux.passing" /> / <Fact k="module.spring-webflux.total" /> | 路由函数、`ServerRequest`/`ServerResponse`、SSE 与流式响应、`WebFilter`、`WebClient`、注解式控制器 |
| `spring-websocket` | `ultrafast-websocket` | 部分实现 | <Fact k="module.spring-websocket.passing" /> / <Fact k="module.spring-websocket.total" /> | `WebSocketHandler`、带 origin 检查的握手、基于 WebSocket 的 STOMP（不支持 SockJS） |

**与 Spring 对比的依据**

- `spring-web`：移植的 `UriComponentsBuilderTests`、`PathPatternTests`、`MediaTypeTests` 和 `ResponseEntityTests`；`fuzz/web` 对路径匹配和请求解析做模糊测试
- `spring-webmvc`：移植的 `ServletAnnotationControllerHandlerMethodTests`、`RequestMappingInfoHandlerMappingTests` 以及请求条件测试；`difftest/run-hello.sh`（对照 Spring Boot 4 的 <Fact k="difftest.hello" /> 个用例）；PetClinic 差分测试（<Fact k="difftest.petclinic" /> 个用例）
- `spring-webflux`：移植的 `WebClientIntegrationTests`、`DefaultServerResponseBuilderTests` 和 `RequestPredicatesTests`；背压测试
- `spring-websocket`：移植的 `StompSubProtocolHandlerTests` 和 `OriginHandshakeInterceptorTests`；SockJS 相关测试标记为不适用

### 消息 {#messaging}

| Spring 模块 | Rust crate | 状态 | 已移植 | 已支持的功能 |
|---|---|---|---:|---|
| `spring-messaging` | `ultrafast-messaging` | 部分实现 | <Fact k="module.spring-messaging.passing" /> / <Fact k="module.spring-messaging.total" /> | `Message`、通道、转换器、STOMP 1.2 编解码器、简单消息代理、`@MessageMapping`、`SimpMessagingTemplate` |
| `spring-jms` | `ultrafast-jms` | 部分实现 | <Fact k="module.spring-jms.passing" /> / <Fact k="module.spring-jms.total" /> | 基于 AMQP 0.9.1（RabbitMQ）和内存消息代理的 `MessagingTemplate`、`@JmsListener` 容器 |

**与 Spring 对比的依据**

- `spring-messaging`：移植的 `MessageHeaderAccessorTests`、`StompDecoderTests`、`MessageBuilderTests` 和 `DefaultSubscriptionRegistryTests`
- `spring-jms`：移植的 `SimpleJmsHeaderMapperTests` 和 `JmsMessagingTemplateTests`；`JMS (RabbitMQ)` 工作流在真实的消息代理上运行该 crate

### 测试支持 {#test-support}

| Spring 模块 | Rust crate | 状态 | 已移植 | 已支持的功能 |
|---|---|---|---:|---|
| `spring-test` | `ultrafast-test` | 部分实现 | <Fact k="module.spring-test.passing" /> / <Fact k="module.spring-test.total" /> | 进程内 MockMvc、请求匹配器、测试 Bean 覆盖与上下文缓存、SQL 测试数据、回环 HTTP 客户端 |
| `spring-core-test` | `ultrafast-core-test` | 部分实现 | <Fact k="module.spring-core-test.passing" /> / <Fact k="module.spring-core-test.total" /> | 测试夹具和资源辅助工具 |

**与 Spring 对比的依据**

- `spring-test`：移植的 `JsonPathResultMatchersTests`、`MockHttpServletRequestBuilderTests` 和 `ContentResultMatchersTests`
- `spring-core-test`：移植的 `ResourceFilesTests`

## Framework 之外 {#beyond-framework}

这些 crate 服务于真实 Spring Boot 应用的 drop-in 构建。它们在台账中的条目统计了全部上游测试，但目前移植的很少；下面列出的对比是它们现阶段的主要依据。

| Spring 项目 | Rust crate | 状态 | 已移植 | 已支持的功能 |
|---|---|---|---:|---|
| `spring-boot`, `spring-boot-autoconfigure` | `ultrafast-boot` | 部分实现 | <Fact k="module.spring-boot.passing" /> / <Fact k="module.spring-boot.total" />, <Fact k="module.spring-boot-autoconfigure.passing" /> / <Fact k="module.spring-boot-autoconfigure.total" /> | 构建期自动配置规划（启动时重新求值）、配置数据与绑定、DataSource、SQL 初始化、Servlet 服务器属性、Jackson 选项、缓存、消息、校验 |
| `spring-boot-actuator` | `ultrafast-actuator` | 部分实现 | <Fact k="module.spring-boot-actuator.passing" /> / <Fact k="module.spring-boot-actuator.total" /> | `health`、`info`、mappings、暴露规则、独立的管理端口、HTTP 和进程指标的 Prometheus 抓取 |
| `spring-data-commons`, `spring-data-jpa` | `ultrafast-data-jpa` | 部分实现 | <Fact k="module.spring-data-jpa.passing" /> / <Fact k="module.spring-data-jpa.total" /> | 派生查询解析（`PartTree`）、生成各数据库方言 SQL 的 JPQL 规划器、对不支持的语法给出带源码位置的错误 |
| `spring-security-*` | `ultrafast-security` | 实验性 | <Fact k="module.spring-security-web.passing" /> / <Fact k="module.spring-security-web.total" />（web） | `HttpSecurity` 和 `FilterChainProxy`、表单登录与 Basic 登录、CSRF、CORS、HS256/RS256 JWT、支持 SpEL 子集的 `@PreAuthorize` |
| `thymeleaf` | `ultrafast-thymeleaf` | 部分实现 | <Fact k="module.thymeleaf.passing" /> / <Fact k="module.thymeleaf.total" /> | PetClinic 用到的 Standard 方言和 Spring 方言子集、缓存、构建期模板预检 |

**与 Spring 对比的依据**

- `spring-boot`, `spring-boot-autoconfigure`：`boot_*` 测试；`tests/petclinic_postgres.rs` 在不使用手写数据库 Bean 的情况下启动手工移植的 PetClinic 上下文
- `spring-boot-actuator`：`InfoEndpointTests` 和 `MappingsEndpointTests` 用例的台账条目（`tests/endpoints.rs`；在已提交的 `compat.json` 快照之后添加）；`petclinic_diff.py` 将 health、info 和 mappings 与运行中的 Java PetClinic 对比
- `spring-data-commons`, `spring-data-jpa`：`tests/jpql.rs` 在同一套测试数据（`tests/hibernate/`）上将查询结果与 Hibernate 7.4 对比；`tests/part_tree.rs` 移植了 `PartTreeUnitTests` 的用例
- `spring-security-*`：在真实的 Spring Boot 4.2 和 Spring Security 上运行的 Java 对照应用与 Rust 示例进行对比：登录、会话、拒绝访问、CSRF 和 JWT
- `thymeleaf`：PetClinic 的 12 个未修改模板，渲染结果与 Spring 7.0.11 上的 Thymeleaf 3.1.7 逐字节一致（`tests/petclinic.rs`）

## 构建工具 {#tooling}

这些 crate 在 Spring 中没有对应物，它们负责把 Java 转换为 Rust。

| Crate | 作用 | 验证方式 |
|---|---|---|
| `ultrafast-javac` | 用 OpenJDK 编译器对 Java 17–25 源码做符号解析；读取 classpath 中的签名 | 与同一 JDK 中的 `javac`、`javap` 和 `jar` 对照测试；固定版本的 PetClinic 和 RealWorld 符号解析，未解析引用为 0 |
| `ultrafast-translate` | 按 Java 语义把 HIR 降级为 Rust；映射注册表 | `tests/golden.rs` 编译 Java 探针并在 JVM 上运行，再将 stdout 与生成的 Rust 对比；`tests/adapter.rs` 对映射的适配器做同样的检查 |
| `ultrafast-cli` | `ultrafast build`、`new`、`migrate` | CLI 测试，包括对固定版本 PetClinic 的迁移，迁移结果必须通过 `cargo check` |
| `ultrafast` | 门面 crate，每个模块对应一个 cargo feature | 工作区构建与测试 |

</div>

<p class="uf-source">来源：<code>README.md</code> (module map), <code>crates/*/Cargo.toml</code>, <code>crates/*/README.md</code>, <code>crates/*/DESIGN.md</code>, <code>crates/*/tests/</code>, <code>compat/compat.json</code>, <code>.github/workflows/</code>.</p>
