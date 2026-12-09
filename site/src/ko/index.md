---
title: 개요
description: spring-ultrafast는 Spring Boot 애플리케이션을 소스 변경 없이 네이티브 Rust 바이너리로 빌드합니다. 이 페이지에서는 프로젝트의 목표와 두 가지 도입 경로, 그리고 현재 동작하는 기능을 설명합니다.
---

# 개요 {#overview}

<img class="uf-banner" src="/banner-light.svg" alt="spring-ultrafast: Rust 기어 rs 배지가 달린 Spring 잎사귀">

spring-ultrafast의 목표는 기존 Spring Boot 애플리케이션을 Java 소스 변경 없이 네이티브 Rust 바이너리로 빌드하고, 이 바이너리가 HTTP 요청에 원래 애플리케이션과 똑같이 응답하게 만드는 것입니다. 빌드 파일은 한 줄만 바뀝니다.

```diff
# Maven plugin (then mvn package)
- spring-boot-maven-plugin
+ io.github.rlaope:ultrafast-maven-plugin

# Gradle plugin ID (then ./gradlew build)
- org.springframework.boot
+ io.github.rlaope.ultrafast
```

Java 소스, `application.yml`, 템플릿, SQL 스크립트는 그대로 둡니다. 애플리케이션을 다시 작성하지 않고 Rust 수준의 시작 시간과 메모리 사용량을 얻는 것이 목표입니다.

::: warning 플러그인은 아직 개발 중입니다
위의 교체는 목표로 하는 빌드 방식을 설명한 것이며, 아직 설치 경로가 아닙니다. Maven 및 Gradle 플러그인은 `main`에서 개발 중이고 아직 배포되지 않았습니다. 이 사이트의 벤치마크 수치는 변환된 애플리케이션이 아니라, PetClinic을 손으로 Rust에 포팅한 버전에서 측정한 것입니다.
:::

## 두 가지 도입 경로 {#two-ways-in}

| | JVM 스타터 | 빌드 플러그인 |
|---|---|---|
| 바꾸는 것 | 의존성 하나 추가: `io.github.rlaope:ultrafast-spring-boot-starter` | Boot 빌드 플러그인을 Ultrafast 플러그인으로 교체 |
| 실행되는 것 | JVM 위의 기존 애플리케이션. Hyper(Rust)가 TCP 리스너와 HTTP/1 파싱을 맡고, Spring MVC, 필터, Jackson, 데이터 접근은 JVM에 그대로 남습니다. | Java 소스에서 생성한 네이티브 실행 파일. 실행 시점에 JVM이 없습니다. |
| 상태 | 실험 단계. 소스에서 `0.1.0-SNAPSHOT`으로 빌드합니다. | 개발 중. 현재는 `ultrafast build --check-only`로 실제 프로젝트를 분석할 수 있습니다. |
| 더 읽기 | [JVM 스타터](./getting-started/jvm-starter.md) | [동작 원리](./how-it-works.md), [ultrafast CLI](./getting-started/cli.md) |

스타터는 첫 단계입니다. 팀이 JVM 애플리케이션을 바꾸지 않은 채로 Rust HTTP 엔진을 측정해 볼 수 있습니다. 프로젝트의 최종 목표는 빌드 플러그인입니다.

## 현재 상태 {#status}

<div class="uf-status">
<div class="works">

#### 현재 동작하는 것

- **Spring Framework 7용 Rust 런타임.** Framework의 22개 모듈이 모두 대응됩니다. 20개는 Rust 구현이 부분적으로 있고, 2개는 컴파일 타임 매크로에 흡수되었습니다. 업스트림 Framework 테스트 <Fact k="ledger.framework.total" />개 중 <Fact k="ledger.framework.passing" />개가 포팅되어 통과합니다(<Fact k="ledger.framework.pct" :digits="1" />%).
- **수작업으로 포팅한 PetClinic.** [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic)은 HTTP 차등 테스트 케이스 <Fact k="difftest.petclinic" />개에서 Java 원본과 같은 결과를 냅니다. 이 테스트 묶음은 CI가 아니라 로컬에서 실행합니다.
- **JVM 스타터(실험 단계).** CI에서 변경하지 않은 PetClinic을 스타터 적용 전후로 비교합니다.
- **Java 프론트엔드.** `ultrafast build --check-only`는 변경하지 않은 PetClinic과 RealWorld 소스를 미해결 참조 0개로 속성 분석(attribution)하고, 아직 Rust 매핑이 없는 외부 심볼을 모두 나열합니다.
- **도구.** `ultrafast new`는 Rust 스타터 프로젝트를 생성하고, `ultrafast migrate`는 Java 소스에서 출발점이 되는 코드와 검토 목록을 만듭니다.

</div>
<div class="not-yet">

#### 아직 안 되는 것

- **한 줄짜리 플러그인 교체.** Maven 및 Gradle 플러그인은 배포되지 않았습니다.
- **변환된 애플리케이션.** 변경하지 않은 애플리케이션을 네이티브 바이너리로 빌드한 사례는 아직 없습니다. 30개 앱 코퍼스에서 네이티브 검사 통과는 <Fact k="corpus.nativePassed" />건, HTTP 스모크 비교 일치는 <Fact k="corpus.smokeMatched" />건입니다.
- **에코시스템 지원 범위.** Spring Boot, Spring Data, Spring Security, Thymeleaf에는 네이티브 런타임 구현이 일부 있지만, 장부의 해당 행에는 지금까지 포팅된 업스트림 테스트가 거의 없거나 전혀 없습니다.
- **배포.** 크레이트는 crates.io에 올라가 있지 않습니다.
- **프로덕션 사용.** 프로젝트는 pre-alpha 단계입니다.

</div>
</div>

첫 공개 마일스톤은 Maven 플러그인만 교체한, 변경하지 않은 Java PetClinic을 빌드해 같은 <Fact k="difftest.petclinic" />개 차등 테스트 케이스를 통과하는 것입니다. 이후 마일스톤은 [drop-in 로드맵](https://github.com/rlaope/spring-ultrafast/blob/main/docs/dropin.md#roadmap-and-coverage)에 정리되어 있습니다.

## 정확성을 측정하는 방법 {#correctness}

동작은 Spring에 대한 설명이 아니라 항상 Spring 자체와 비교해 검증합니다.

- **업스트림 테스트.** Spring의 JUnit 테스트를 원래 이름 그대로 Rust로 포팅하고, 모듈별로 [호환성 장부](./compatibility.md#ledger)에 기록합니다. JVM에서만 의미가 있는 테스트는 사유와 함께 해당 없음(not applicable)으로 기록하며, 통과로 집계하지 않습니다.
- **HTTP 차등 테스트.** 같은 요청을 Java 애플리케이션과 그에 대응하는 Rust 애플리케이션에 보내고 응답을 비교합니다. `difftest/run-hello.sh`는 요청 <Fact k="difftest.hello" />개를, PetClinic 테스트 묶음은 <Fact k="difftest.petclinic" />개를 보냅니다.
- **JVM 골든 테스트.** 변환기는 Java 프로브를 실제 JDK로 컴파일해 실행한 다음, 생성된 Rust를 컴파일해 stdout을 바이트 단위로 비교합니다.
- **안전하게 실패(fail closed).** 빌드가 보존할 수 없는 구문을 만나면 `UF` 진단 코드, 소스 위치, 미리 채워진 이슈 링크와 함께 빌드를 중단합니다. 조용히 다르게 동작하는 바이너리는 절대 만들지 않습니다. [변환이 멈추는 지점](./how-it-works.md#limits)을 참고하세요.

## 다음으로 읽을 문서 {#next}

- [동작 원리](./how-it-works.md): Spring이 시작할 때 하는 일과, 빌드가 그 작업을 컴파일 타임으로 옮기는 방법.
- [모듈 맵](./module-map.md): Spring 모듈별 대응 Rust 크레이트와 이를 뒷받침하는 테스트.
- [호환성](./compatibility.md)과 [벤치마크](./benchmarks.md): 측정된 현재 상태.
- [기여하기](./contributing.md): 매핑 추가, 지원되지 않는 API 보고, Spring 테스트 포팅.

<p class="uf-source">출처: <code>README.md</code>, <code>docs/dropin.md</code>, <code>compat/compat.json</code>, <code>corpus/dashboard.json</code>, <code>difftest/</code>, <code>jvm/starter/README.md</code>.</p>
