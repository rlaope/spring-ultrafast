---
title: 모듈 맵
description: Spring 모듈별로 이를 대신하는 Rust 크레이트, 현재 상태, Spring과 비교하는 테스트를 정리합니다.
---

# 모듈 맵 {#module-map}

각 Spring 모듈은 Rust 크레이트에 대응하거나, 그 역할이 빌드로 옮겨 가기 때문에 컴파일 타임 매크로에 흡수됩니다. 파사드 크레이트 `ultrafast`는 같은 짧은 이름(`web`, `webmvc`, `tx`, `jdbc`, …)의 cargo feature 뒤에서 각 크레이트를 다시 내보냅니다(re-export).

이 페이지에서 사용하는 상태는 다음과 같습니다.

- **부분 지원**(partial): 크레이트가 동작하고 테스트와 예제가 있으며, 알려진 차이가 `docs/compat/`에 정리되어 있습니다. 아직 Spring의 적용 가능한 테스트를 모두 통과한 모듈은 없습니다.
- **흡수**(absorbed): 모듈의 역할이 컴파일 타임에 수행되므로 런타임 크레이트가 없습니다.
- **실험 단계**(experimental): 네이티브 런타임 어댑터는 있지만, 이 모듈에 대한 변경하지 않은 Java 설정은 아직 변환되지 않습니다.

"포팅" 열은 업스트림 테스트 중 Rust로 포팅되어 통과하는 비율입니다. 값은 [`compat/compat.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/compat.json)에서 가져오며, 집계 규칙은 [호환성](./compatibility.md#ledger)을 참고하세요.

<div class="uf-modules">

## Spring Framework {#framework}

### 코어 컨테이너 {#core-container}

| Spring 모듈 | Rust 크레이트 | 상태 | 포팅 | 동작하는 기능 |
|---|---|---|---:|---|
| `spring-core` | `ultrafast-core` | 부분 지원 | <Fact k="module.spring-core.passing" /> / <Fact k="module.spring-core.total" /> | 타입 키, `OrderComparator`, `ConversionService`, 리소스, `Environment`, 프로퍼티 소스, 플레이스홀더, 프로파일 |
| `spring-beans` | `ultrafast-beans` | 부분 지원 | <Fact k="module.spring-beans.passing" /> / <Fact k="module.spring-beans.total" /> | `DefaultListableBeanFactory`: primary/fallback/priority 해결, 스코프, 별칭, 생명주기, 후처리기, `ObjectProvider` |
| `spring-context` | `ultrafast-context` + `ultrafast-macros` | 부분 지원 | <Fact k="module.spring-context.passing" /> / <Fact k="module.spring-context.total" /> | `ApplicationContext`, 스테레오타입, `@Configuration`/`@Bean`, `@Value`, `@Profile`, `@ConfigurationProperties`, 이벤트, `SmartLifecycle`, 컴파일 타임 의존성 그래프 검사 |
| `spring-context-indexer` | `ultrafast-macros`에 흡수 | 흡수 | <Fact k="module.spring-context-indexer.passing" /> / <Fact k="module.spring-context-indexer.total" /> | 등록이 빌드 타임에 이루어지므로 생성할 인덱스가 없음 |
| `spring-context-support` | `ultrafast-context-support` | 부분 지원 | <Fact k="module.spring-context-support.passing" /> / <Fact k="module.spring-context-support.total" /> | moka 기반 `@Cacheable`/`@CachePut`/`@CacheEvict`, `@Scheduled`(fixed rate, fixed delay, cron), `@Async`, SMTP 메일 |
| `spring-expression` | `ultrafast-expression` | 부분 지원 | <Fact k="module.spring-expression.passing" /> / <Fact k="module.spring-expression.total" /> | SpEL 파서와 평가기: 연산자, 선택과 프로젝션, 템플릿, 레지스트리를 통한 `T(..)`와 `@bean` |
| `spring-instrument` | 애트리뷰트 매크로에 흡수 | 흡수 | <Fact k="module.spring-instrument.passing" /> / <Fact k="module.spring-instrument.total" /> | JVM 에이전트나 로드 타임 위빙이 없음. 매크로가 컴파일 타임에 위빙 |

**Spring과 비교하는 방법**

- `spring-core`: `DefaultConversionServiceTests`, `StandardEnvironmentTests`, `ProfilesTests`, `PropertySourcesPropertyResolverTests` 같은 업스트림 테스트를 포팅
- `spring-beans`: `DefaultListableBeanFactoryTests`, `AutowiredAnnotationBeanPostProcessorTests`, `CustomEditorTests`를 포팅
- `spring-context`: `ConfigurationClassPostProcessorTests`, `GenericApplicationContextTests`, `AnnotationConfigApplicationContextTests`를 포팅. `crates/ultrafast-macros/tests/ui/`의 `trybuild` 컴파일 실패 테스트로 빈 누락, 모호한 빈, 순환 의존성에 대한 오류를 고정
- `spring-context-support`: `CronExpressionTests`, `TransactionAwareCacheDecoratorTests`, 캐시 매니저 테스트를 포팅
- `spring-expression`: `ParsingTests`, `SpelDocumentationTests`, `OperatorTests`를 포팅

### AOP와 트랜잭션 {#aop-tx}

| Spring 모듈 | Rust 크레이트 | 상태 | 포팅 | 동작하는 기능 |
|---|---|---|---:|---|
| `spring-aop` | `ultrafast-aop` | 부분 지원 | <Fact k="module.spring-aop.passing" /> / <Fact k="module.spring-aop.total" /> | before/after/around 어드바이스를 지원하는 `#[aspect]`, AspectJ 스타일 포인트컷, 컴파일 타임 위빙(같은 크레이트의 애스펙트만) |
| `spring-aspects` | `ultrafast-aspects` | 부분 지원 | <Fact k="module.spring-aspects.passing" /> / <Fact k="module.spring-aspects.total" /> | `AnnotationTransactionAspect`(`#[transactional]` 위빙) |
| `spring-tx` | `ultrafast-tx` | 부분 지원 | <Fact k="module.spring-tx.passing" /> / <Fact k="module.spring-tx.total" /> | `PlatformTransactionManager` 엔진, 7가지 전파(propagation) 모드 전체, 롤백 규칙, `TransactionTemplate`, 동기화. 트랜잭션 상태는 tokio task-local에 보관 |

**Spring과 비교하는 방법**

- `spring-aop`: `AspectJExpressionPointcutTests`, `MethodMatchersTests`, 그리고 `CglibAopProxyKotlinTests`와 `JdkDynamicAopProxyKotlinTests`의 프록시 동작 케이스를 포팅
- `spring-aspects`: `TransactionAspectTests`를 포팅
- `spring-tx`: `AbstractTransactionAspectTests`, `TransactionSupportTests`와 그 리액티브 버전을 포팅

### 데이터 접근 {#data-access}

| Spring 모듈 | Rust 크레이트 | 상태 | 포팅 | 동작하는 기능 |
|---|---|---|---:|---|
| `spring-jdbc` | `ultrafast-jdbc` | 부분 지원 | <Fact k="module.spring-jdbc.passing" /> / <Fact k="module.spring-jdbc.total" /> | `JdbcTemplate`, `NamedParameterJdbcTemplate`, `SimpleJdbcInsert`, `DataSourceTransactionManager`, SQLSTATE 변환. PostgreSQL, MySQL, MariaDB. SQLite용으로 컴파일되는 H2 초기화 스크립트 |
| `spring-r2dbc` | `ultrafast-r2dbc` | 부분 지원 | <Fact k="module.spring-r2dbc.passing" /> / <Fact k="module.spring-r2dbc.total" /> | `DatabaseClient`, 바인드 마커, 이름 있는 파라미터, `R2dbcTransactionManager` |
| `spring-orm` | `ultrafast-orm` | 부분 지원 | <Fact k="module.spring-orm.passing" /> / <Fact k="module.spring-orm.total" /> | 엔티티 및 리포지토리 매크로, CRUD, 파생 쿼리와 이름 있는 쿼리, 페이징, 명시적 연관 관계 로딩. JPA 프로바이더와 지연 로딩 프록시는 없음 |
| `spring-oxm` | `ultrafast-oxm` | 부분 지원 | <Fact k="module.spring-oxm.passing" /> / <Fact k="module.spring-oxm.total" /> | serde와 quick-xml 기반 `Marshaller`/`Unmarshaller`, `application/xml` 코덱 |

**Spring과 비교하는 방법**

- `spring-jdbc`: `JdbcTemplateTests`, `JdbcTemplateQueryTests`, `DataSourceTransactionManagerTests`를 포팅. `Database CI` 워크플로가 PostgreSQL 17, MySQL 8.4, MariaDB 11.4를 대상으로 테스트 묶음을 실행하고, PetClinic 데이터 행을 실제 H2와 비교
- `spring-r2dbc`: `NamedParameterUtilsTests`, `DefaultDatabaseClientTests`, 바인드 마커 테스트를 포팅. 데이터베이스 통합 테스트
- `spring-orm`: `JpaTransactionManagerTests`와 `AbstractContainerEntityManagerFactoryIntegrationTests` 케이스를 PostgreSQL 대상으로 포팅. PetClinic 리포지토리
- `spring-oxm`: `XStreamMarshallerTests`와 `Jaxb2MarshallerTests` 케이스를 포팅

### 웹 {#web}

| Spring 모듈 | Rust 크레이트 | 상태 | 포팅 | 동작하는 기능 |
|---|---|---|---:|---|
| `spring-web` | `ultrafast-web` | 부분 지원 | <Fact k="module.spring-web.passing" /> / <Fact k="module.spring-web.total" /> | HTTP 모델, `MediaType` 협상, `PathPattern`, 코덱, CORS, `UriComponentsBuilder`, `RestClient` |
| `spring-webmvc` | `ultrafast-webmvc` + `ultrafast-web-macros` | 부분 지원 | <Fact k="module.spring-webmvc.passing" /> / <Fact k="module.spring-webmvc.total" /> | hyper 기반 `DispatcherServlet` 파이프라인, `@RestController`, 인자 리졸버, 검증, `@ExceptionHandler`/`@ControllerAdvice`, 인터셉터, 뷰 리졸버 |
| `spring-webflux` | `ultrafast-webflux` | 부분 지원 | <Fact k="module.spring-webflux.passing" /> / <Fact k="module.spring-webflux.total" /> | 라우터 함수, `ServerRequest`/`ServerResponse`, SSE와 스트리밍, `WebFilter`, `WebClient`, 애노테이션 기반 컨트롤러 |
| `spring-websocket` | `ultrafast-websocket` | 부분 지원 | <Fact k="module.spring-websocket.passing" /> / <Fact k="module.spring-websocket.total" /> | `WebSocketHandler`, origin 검사를 포함한 핸드셰이크, WebSocket 위의 STOMP(SockJS 제외) |

**Spring과 비교하는 방법**

- `spring-web`: `UriComponentsBuilderTests`, `PathPatternTests`, `MediaTypeTests`, `ResponseEntityTests`를 포팅. `fuzz/web`으로 경로 매칭과 요청 파싱을 검사
- `spring-webmvc`: `ServletAnnotationControllerHandlerMethodTests`, `RequestMappingInfoHandlerMappingTests`, 요청 조건 테스트를 포팅. `difftest/run-hello.sh`(Spring Boot 4 대상 케이스 <Fact k="difftest.hello" />개). PetClinic 차등 테스트(케이스 <Fact k="difftest.petclinic" />개)
- `spring-webflux`: `WebClientIntegrationTests`, `DefaultServerResponseBuilderTests`, `RequestPredicatesTests`를 포팅. 배압(backpressure) 테스트
- `spring-websocket`: `StompSubProtocolHandlerTests`와 `OriginHandshakeInterceptorTests`를 포팅. SockJS 테스트는 해당 없음으로 표시

### 메시징 {#messaging}

| Spring 모듈 | Rust 크레이트 | 상태 | 포팅 | 동작하는 기능 |
|---|---|---|---:|---|
| `spring-messaging` | `ultrafast-messaging` | 부분 지원 | <Fact k="module.spring-messaging.passing" /> / <Fact k="module.spring-messaging.total" /> | `Message`, 채널, 컨버터, STOMP 1.2 코덱, 단순 브로커, `@MessageMapping`, `SimpMessagingTemplate` |
| `spring-jms` | `ultrafast-jms` | 부분 지원 | <Fact k="module.spring-jms.passing" /> / <Fact k="module.spring-jms.total" /> | AMQP 0.9.1(RabbitMQ) 및 인메모리 브로커 기반 `MessagingTemplate`, `@JmsListener` 컨테이너 |

**Spring과 비교하는 방법**

- `spring-messaging`: `MessageHeaderAccessorTests`, `StompDecoderTests`, `MessageBuilderTests`, `DefaultSubscriptionRegistryTests`를 포팅
- `spring-jms`: `SimpleJmsHeaderMapperTests`와 `JmsMessagingTemplateTests`를 포팅. `JMS (RabbitMQ)` 워크플로가 실제 브로커를 대상으로 크레이트를 실행

### 테스트 지원 {#test-support}

| Spring 모듈 | Rust 크레이트 | 상태 | 포팅 | 동작하는 기능 |
|---|---|---|---:|---|
| `spring-test` | `ultrafast-test` | 부분 지원 | <Fact k="module.spring-test.passing" /> / <Fact k="module.spring-test.total" /> | 프로세스 내 MockMvc, 요청 매처, 테스트 빈 오버라이드와 컨텍스트 캐싱, SQL 픽스처, 루프백 HTTP 클라이언트 |
| `spring-core-test` | `ultrafast-core-test` | 부분 지원 | <Fact k="module.spring-core-test.passing" /> / <Fact k="module.spring-core-test.total" /> | 테스트 픽스처와 리소스 헬퍼 |

**Spring과 비교하는 방법**

- `spring-test`: `JsonPathResultMatchersTests`, `MockHttpServletRequestBuilderTests`, `ContentResultMatchersTests`를 포팅
- `spring-core-test`: `ResourceFilesTests`를 포팅

## Framework 바깥의 프로젝트 {#beyond-framework}

이 크레이트들은 실제 Spring Boot 애플리케이션의 drop-in 빌드를 위해 존재합니다. 장부의 해당 행은 업스트림 테스트를 모두 집계하지만 지금까지 포팅된 것은 많지 않으며, 현재로서는 아래의 비교가 주된 근거입니다.

| Spring 프로젝트 | Rust 크레이트 | 상태 | 포팅 | 동작하는 기능 |
|---|---|---|---:|---|
| `spring-boot`, `spring-boot-autoconfigure` | `ultrafast-boot` | 부분 지원 | <Fact k="module.spring-boot.passing" /> / <Fact k="module.spring-boot.total" />, <Fact k="module.spring-boot-autoconfigure.passing" /> / <Fact k="module.spring-boot-autoconfigure.total" /> | 시작 시 재평가를 포함한 빌드 타임 자동 설정 계획, 설정 데이터와 바인딩, DataSource, SQL 초기화, 서블릿 서버 프로퍼티, Jackson 옵션, 캐시, 메시지, 검증 |
| `spring-boot-actuator` | `ultrafast-actuator` | 부분 지원 | <Fact k="module.spring-boot-actuator.passing" /> / <Fact k="module.spring-boot-actuator.total" /> | `health`, `info`, 매핑, 노출 규칙, 별도 관리 포트, HTTP 및 프로세스 메트릭의 Prometheus 스크레이프 |
| `spring-data-commons`, `spring-data-jpa` | `ultrafast-data-jpa` | 부분 지원 | <Fact k="module.spring-data-jpa.passing" /> / <Fact k="module.spring-data-jpa.total" /> | 파생 쿼리 파싱(`PartTree`), 방언별 SQL을 생성하는 JPQL 플래너, 지원되지 않는 문법에 대한 소스 위치 포함 오류 |
| `spring-security-*` | `ultrafast-security` | 실험 단계 | <Fact k="module.spring-security-web.passing" /> / <Fact k="module.spring-security-web.total" /> (web) | `HttpSecurity`와 `FilterChainProxy`, 폼 및 Basic 로그인, CSRF, CORS, HS256/RS256 JWT, SpEL 일부를 지원하는 `@PreAuthorize` |
| `thymeleaf` | `ultrafast-thymeleaf` | 부분 지원 | <Fact k="module.thymeleaf.passing" /> / <Fact k="module.thymeleaf.total" /> | PetClinic이 사용하는 Standard 및 Spring 방언의 일부, 캐시, 빌드 타임 템플릿 사전 검사 |

**Spring과 비교하는 방법**

- `spring-boot`, `spring-boot-autoconfigure`: `boot_*` 테스트. `tests/petclinic_postgres.rs`는 수작업으로 작성한 데이터베이스 빈 없이 수작업 포팅 PetClinic 컨텍스트를 시작
- `spring-boot-actuator`: `InfoEndpointTests`와 `MappingsEndpointTests` 케이스에 대한 장부 항목(`tests/endpoints.rs`, 커밋된 `compat.json` 스냅샷 이후에 추가됨). `petclinic_diff.py`가 health, info, mappings를 실행 중인 Java PetClinic과 비교
- `spring-data-commons`, `spring-data-jpa`: `tests/jpql.rs`가 같은 픽스처(`tests/hibernate/`)에서 쿼리 결과를 Hibernate 7.4와 비교. `tests/part_tree.rs`는 `PartTreeUnitTests` 케이스를 포팅
- `spring-security-*`: 실제 Spring Boot 4.2와 Spring Security 위에서 동작하는 Java 쌍둥이 애플리케이션을 Rust 샘플과 비교: 로그인, 세션, 접근 거부, CSRF, JWT
- `thymeleaf`: 수정하지 않은 PetClinic 템플릿 12개가 Spring 7.0.11 위의 Thymeleaf 3.1.7과 바이트 단위로 같게 렌더링됨(`tests/petclinic.rs`)

## 빌드 도구 {#tooling}

이 크레이트들에는 대응하는 Spring 모듈이 없습니다. Java를 Rust로 바꾸는 역할을 합니다.

| 크레이트 | 역할 | 검증 방법 |
|---|---|---|
| `ultrafast-javac` | OpenJDK 컴파일러로 Java 17–25 소스를 속성 분석하고 클래스패스 시그니처를 읽음 | 같은 JDK의 `javac`, `javap`, `jar`와 비교하는 테스트. 고정된 PetClinic과 RealWorld를 미해결 참조 0개로 속성 분석 |
| `ultrafast-translate` | HIR을 Java 의미론에 맞게 Rust로 lowering. 매핑 레지스트리 | `tests/golden.rs`가 Java 프로브를 컴파일해 JVM에서 실행하고 stdout을 생성된 Rust와 비교. `tests/adapter.rs`는 매핑된 어댑터에 대해 같은 검사를 수행 |
| `ultrafast-cli` | `ultrafast build`, `new`, `migrate` | CLI 테스트. 고정된 PetClinic을 마이그레이션한 결과가 `cargo check`를 통과해야 함 |
| `ultrafast` | 모듈마다 cargo feature 하나를 두는 파사드 크레이트 | 워크스페이스 빌드와 테스트 |

</div>

<p class="uf-source">출처: <code>README.md</code> (module map), <code>crates/*/Cargo.toml</code>, <code>crates/*/README.md</code>, <code>crates/*/DESIGN.md</code>, <code>crates/*/tests/</code>, <code>compat/compat.json</code>, <code>.github/workflows/</code>.</p>
