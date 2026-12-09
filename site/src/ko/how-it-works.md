---
title: 동작 원리
description: Spring Boot 애플리케이션이 시작할 때와 요청을 처리할 때 하는 일, 그리고 spring-ultrafast가 그 결정을 빌드 타임으로 옮기는 방법을 설명합니다.
---

# 동작 원리 {#how-it-works}

Spring Boot 애플리케이션은 구조의 대부분을 시작하는 동안 결정합니다. 어떤 빈이 존재하는지, 빈들이 어떻게 연결되는지, 어떤 메서드에 어드바이스가 적용되는지, 어떤 URL이 어떤 메서드로 가는지가 이때 정해집니다. spring-ultrafast는 같은 Spring 규칙으로 같은 결정을 내리지만, 이를 빌드 타임에 수행하고 평범한 Rust 코드로 출력합니다. 이 페이지에서는 두 방식을 단계별로 비교합니다.

::: info 이 페이지의 범위
여기서 설명하는 런타임 크레이트와 컴파일 타임 컨테이너는 실제로 존재하며 테스트되고 있습니다. 변경하지 않은 Java 소스에서 바이너리까지 가는 경로(빌드 플러그인)는 아직 개발 중이며, 이 페이지에서 그중 어느 부분이 현재 존재하는지 표시합니다.
:::

## Spring이 시작할 때 하는 일 {#spring-startup}

`SpringApplication.run`이 JVM에서 일반적인 Boot 웹 애플리케이션을 시작하면, 첫 요청을 처리하기 전에 대략 다음과 같은 일이 일어납니다.

1. **JVM 시작.** JVM이 애플리케이션 jar와 의존성에서 클래스를 로드하고 검증하고 링크합니다. 코드는 인터프리터에서 실행을 시작하고, 자주 실행되는 메서드는 나중에 JIT가 컴파일합니다.
2. **자동 설정.** Boot가 클래스패스에 있는 자동 설정 후보를 읽고, 그 조건(`@ConditionalOnClass`, `@ConditionalOnMissingBean`, `@ConditionalOnProperty`, …)을 클래스패스, 그때까지 등록된 빈 정의, `Environment`에 대해 평가합니다.
3. **컴포넌트 스캔과 의존성 주입.** `@SpringBootApplication` 패키지 아래의 클래스패스를 스캔해 스테레오타입을 찾습니다. 리플렉션으로 애노테이션을 읽어 `BeanDefinition`을 만들고, 생성자를 고르고, 타입·한정자(qualifier)·`@Primary`로 의존성을 해결합니다.
4. **프록시.** 빈 후처리기가 어드바이스가 필요한 빈(`@Transactional`, `@Cacheable`, 애스펙트)을 런타임에 생성한 JDK 동적 프록시나 CGLIB 서브클래스로 감쌉니다.
5. **Spring Data 리포지토리.** Spring Data는 리포지토리 인터페이스마다 시작 시점에 구현체를 만듭니다. `findByLastNameStartingWith` 같은 쿼리 메서드 이름을 파싱하고, JPQL 쿼리를 준비하고, 이를 프록시로 감쌉니다.
6. **URL 매핑과 Tomcat.** `RequestMappingHandlerMapping`이 컨트롤러 메서드에서 `@RequestMapping` 계열 애노테이션을 살펴보고 메서드마다 `RequestMappingInfo`를 등록합니다. 그다음 내장 Tomcat이 커넥터를 엽니다.

이후 요청 하나는 여러 계층을 거칩니다.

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

모든 단계가 잘 동작하고, JIT 워밍업이 끝나면 정상 상태(steady state)의 성능도 빠릅니다. 대신 비용을 시작 시간(스캔, 리플렉션, 프록시 생성, 클래스 로딩)과 메모리(클래스 메타데이터, JIT 코드, 객체 헤더, GC 여유 공간)로 치릅니다.

## 같은 결정을 빌드 타임에 {#build-time}

spring-ultrafast는 Spring의 규칙을 그대로 따르되, 이를 빌드하는 동안 평가합니다. 변경하지 않은 Java 애플리케이션에 대해 목표로 하는 파이프라인은 다음과 같습니다.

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

1. **Java 해석.** Maven 또는 Gradle이 빌드 클래스패스를 넘겨주고 `ultrafast build`를 호출합니다. [`ultrafast-javac`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-javac)는 OpenJDK의 컴파일러를 직접 구동해 Java 17–25 소스를 파싱하고 속성 분석합니다. jar에서 `.class` 시그니처를 읽고, 모든 참조가 정확한 심볼과 오버로드를 가리키는 타입이 지정된 HIR을 반환합니다. 빌드에는 JDK가 필요하지만, 결과 바이너리는 JDK를 사용하지 않습니다.
2. **Rust 생성.** [`ultrafast-translate`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-translate)는 HIR을 Java의 객체 모델을 구현하는 Rust 소스로 낮춥니다(lowering). 동일성(identity), 상속, null, 예외, 제네릭과 타입 소거, 박싱, UTF-16 문자열, 람다, 내부 클래스, 정적 초기화, enum, record가 여기에 포함됩니다. 바이트코드를 실행하지는 않습니다.
3. **외부 심볼 매핑.** JDK, Spring, Jakarta 및 기타 라이브러리 호출은 [매핑 레지스트리](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md)를 통해 연결됩니다. 매핑 레지스트리는 Java 심볼과 디스크립터를 런타임 크레이트의 Rust 함수에 연결하는 TOML 항목입니다. 항목이 없는 심볼은 스텁으로 대체되지 않고 빌드 오류(`UF0001`)가 됩니다.
4. **애플리케이션 연결.** 생성된 코드는 Spring 런타임 크레이트 위에서 실행됩니다. `ultrafast-boot`는 클래스패스와 빌드 타임 프로퍼티를 기준으로 빌드 타임에 자동 설정 빈을 고르고, 프로파일을 사용하는 `@ConditionalOnProperty`처럼 런타임 환경에 따라 달라지는 조건은 시작 계획(startup plan)으로 남겨 둡니다.
5. **리소스 보존.** 설정 파일, 템플릿, 정적 파일, 메시지 번들, SQL 스크립트는 바이트 단위로 그대로 복사되고 Spring Boot 방식대로 로드됩니다.

런타임 크레이트(4단계)는 현재 빌드되고 테스트되고 있습니다. 프론트엔드와 변환기(1–3단계)는 실제 프로젝트에서 check-only 모드로 실행됩니다. 변경하지 않은 애플리케이션 전체를 처음부터 끝까지 빌드하는 것은 아직 남아 있는 마일스톤입니다.

### 컴파일 타임 컨테이너 {#container}

프레임워크를 대상으로 직접 작성한 Rust 코드에서는 같은 이동이 이미 완료되어 있습니다. 시작 시점에 컴포넌트 스캔과 리플렉션이 하던 일을 절차적 매크로가 대신합니다.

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

클래스패스 스캔도, 리플렉션을 통한 생성자 호출도 없습니다. `#[transactional]` 같은 어드바이스는 프록시 대신 매크로가 메서드 본문에 직접 써 넣기 때문에, 한 빈의 메서드에서 같은 빈의 다른 메서드를 호출하는 경우에도 어드바이스가 적용됩니다. Spring의 프록시 모드에서는 이런 자기 호출(self-invocation)에 어드바이스가 적용되지 않습니다. 자세한 내용: [`docs/architecture.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/architecture.md).

## `@GetMapping` 하나, 두 가지 방식 {#getmapping}

[hello-web 차등 테스트](https://github.com/rlaope/spring-ultrafast/tree/main/difftest)의 같은 엔드포인트입니다. 이 테스트는 두 애플리케이션에 요청 <Fact k="difftest.hello" />개를 보내고 응답이 동일할 것을 요구합니다.

<div class="uf-compare">
<div>

Java (Spring Boot)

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

Rust (spring-ultrafast 런타임)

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

| 단계 | JVM 위의 Spring | spring-ultrafast |
|---|---|---|
| 컨트롤러 찾기 | 시작 시점의 컴포넌트 스캔이 리플렉션으로 `@RestController`를 읽음 | `#[rest_controller]`가 컴파일 타임에 컴포넌트를 등록 |
| 라우트 등록 | `RequestMappingHandlerMapping`이 시작 시점에 메서드를 살펴보고 `RequestMappingInfo`를 만듦 | 매크로가 `impl Controller`를 생성하고, 그 `handler_methods()`가 `RequestMappingInfo`와 `invoke` 클로저를 담은 `HandlerMethod`를 반환 |
| 요청 매칭 | `RequestMappingInfo` 조건, `compareTo`로 정렬 | 같은 조건 클래스와 정렬 순서를 포팅한 구현(`ultrafast-webmvc`, Spring의 테스트로 검증) |
| `name` 바인딩 | `RequestParamMethodArgumentResolver`와 변환 서비스 | 이 파라미터용으로 생성된 코드, 같은 기본값 및 변환 규칙 적용 |
| 메서드 호출 | `InvocableHandlerMethod`를 거친 `Method.invoke` | 생성된 클로저 안에서 직접 호출 |
| 본문 쓰기 | 콘텐츠 협상 후 `StringHttpMessageConverter` | 등록된 코덱을 대상으로 같은 방식의 협상 |

drop-in 경로에서는 왼쪽의 Java 소스가 입력이고, 변환기가 오른쪽의 등록 코드를 만들어 내야 합니다. 이 애노테이션에는 현재 아직 레지스트리 항목이 없습니다. 커밋된 PetClinic check-only 보고서의 매핑되지 않은 심볼 목록에 `org.springframework.web.bind.annotation.GetMapping`이 들어 있습니다.

## 왜 빠른가, 그리고 어디서는 빠르지 않은가 {#performance}

**시작 시간.** 네이티브 바이너리는 클래스를 로드하거나 검증하지 않고, 클래스패스를 스캔하지 않으며, 프록시를 생성하지 않습니다. 시작 시간의 대부분은 소켓과 데이터베이스 커넥션 풀을 여는 데 쓰입니다. 수작업으로 포팅한 PetClinic은 <Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms 만에 첫 HTTP 200에 도달합니다. JVM은 <Fact k="bench.hand.rows.jvm.startup.median" ms /> ms, GraalVM 네이티브 이미지는 <Fact k="bench.hand.rows.native.startup.median" ms /> ms입니다(3회 반복의 중앙값, 측정 조건은 [벤치마크](./benchmarks.md) 참고).

**메모리.** Rust 구조체에는 객체 헤더가 없고 필드가 인라인으로 저장됩니다. 메모리는 소유자가 스코프를 벗어날 때 해제되므로, GC 여유 공간을 따로 잡아 둘 필요도 없고 클래스 메타데이터 영역도 없습니다. 같은 측정에서 유휴 RSS는 Rust 포트가 <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB, JVM이 <Fact k="bench.hand.rows.jvm.rssIdle.median" /> MB였습니다. 대용량 캐시처럼 애플리케이션 데이터가 메모리의 대부분을 차지하면 이 차이는 줄어듭니다.

**호출 경로.** 디스패치, 어드바이스, 트랜잭션은 프록시와 인터셉터 목록을 거치는 리플렉션 호출이 아니라, 컴파일러가 인라인할 수 있는 평범한 함수 호출입니다. JSON은 처음 사용할 때 찾아내는 직렬화기가 아니라 타입별로 생성된 `serde` 코드가 씁니다.

**처리량 차이가 더 작은 이유.** HotSpot JIT의 워밍업이 끝나면 핫 패스는 최적화된 기계어로 실행되고, 일반적인 요청에서 남은 시간의 상당 부분은 데이터베이스에서 소비됩니다. 그러면 마이크로초 단위로 측정되는 프레임워크 오버헤드는 큰 차이를 만들지 못합니다. 촘촘한 숫자 연산이나 문자열 루프는 C2와 Rust에서 비슷한 속도를 냅니다. 차이는 최고 속도가 아니라 워밍업 시간에 있습니다. 지금까지 프로젝트의 처리량 측정은 부하가 걸린 호스트에서 이루어졌으므로 성능 주장의 근거로 사용하지 않습니다.

## 변환이 멈추는 지점 {#limits}

어떤 Java 프로그램은 실행 중에만 자신의 구조를 결정합니다. 이런 경우 변환기는 추측하지 않습니다. 해당 구문을 소스 위치에서 거부하고, 빌드는 실패합니다. 예를 들면 다음과 같습니다.

- 런타임에 클래스를 생성하거나 로드하는 경우(`ClassLoader`, 동적 프록시, 바이트코드 생성)
- 빌드가 볼 수 없는 타입에 대한 임의의 리플렉션
- 매핑이 없는 모든 외부 API, 그리고 lowering이 아직 구현하지 않은 모든 언어 구문

이런 진단은 모두 같은 형태이며, 링크를 열면 내용이 미리 채워진 [지원되지 않는 API 이슈](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml)가 열립니다.

```text
UF<code> unsupported <what> at <file>:<line>
https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&...
```

커밋된 PetClinic 보고서의 실제 항목: `PetClinicRuntimeHints.java:36`은 `java.lang.ClassLoader`를 사용하며, 이는 `UF0001`로 보고됩니다.

| 코드 | 발생 위치 | 의미 |
|---|---|---|
| `UF0001` | `ultrafast-translate` | 외부 Java 타입, 메서드, 필드 또는 애노테이션에 매핑이 없음 |
| `UF0002` | `ultrafast-translate` | Java 언어 구문을 lowering할 수 없음(예: `native` 메서드) |
| `UF0100` | `ultrafast-boot` | 지원되지 않는 Boot 설정 |
| `UF0101` | `ultrafast-javac` | javac가 속성 분석 오류를 보고함 |
| `UF0102` | `ultrafast-javac` | Java 트리를 심볼에 바인딩할 수 없음 |
| `UF0103` | `ultrafast-security-macros` | `@PreAuthorize` SpEL 표현식이 지원 범위를 벗어남 |
| `UF0110` | `ultrafast-thymeleaf` | 지원되지 않는 Thymeleaf 템플릿 구문 |
| `UF0200` | `ultrafast-data-jpa` | JPQL 쿼리가 지원 문법을 벗어남 |
| `UF0201` | `ultrafast-data-jpa` | 파생 리포지토리 쿼리의 실행 계획을 세울 수 없음 |
| `UF0300` | `ultrafast-jdbc` | 초기화 스크립트의 H2 SQL 구문이 지원되지 않음 |

이 표의 바탕에 있는 원칙은 이렇습니다. 빌드는 관찰 가능한 Java와 Spring의 동작을 보존하거나, 아니면 중단합니다. 조용히 다르게 동작하는 바이너리를 만들지 않으며, 애플리케이션을 다시 작성하라고 요구하지도 않습니다.

<p class="uf-source">출처: <code>docs/architecture.md</code>, <code>docs/dropin.md</code>, <code>docs/design/java-to-rust.md</code>, <code>docs/design/mapping-registry.md</code>, <code>docs/design/boot.md</code>, <code>crates/ultrafast-webmvc/DESIGN.md</code>, <code>crates/ultrafast-web-macros/src/lib.rs</code>, <code>difftest/java/hello-web</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
