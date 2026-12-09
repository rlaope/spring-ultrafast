---
title: 호환성
description: 포팅된 업스트림 테스트의 호환성 장부, 모듈별 차이 노트, 30개 애플리케이션 코퍼스를 정리합니다.
---

# 호환성 {#compatibility}

호환성은 세 곳에서 측정합니다. Rust로 포팅한 Spring의 테스트(장부), 다르게 동작하거나 빠져 있는 동작에 대한 기록(차이 노트), 변경 없이 분석한 실제 애플리케이션(코퍼스)입니다. 이 페이지의 모든 수치는 사이트를 빌드할 때 저장소의 파일에서 읽어 옵니다.

## 호환성 장부 {#ledger}

업스트림 JUnit 테스트가 정확성의 기준(oracle)입니다. 모듈마다 장부 파일 [`compat/mapping/<module>.toml`](https://github.com/rlaope/spring-ultrafast/tree/main/compat/mapping)이 있으며, 이 파일은 Spring 테스트를 그것을 포팅한 Rust 테스트에 대응시킵니다.

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust   = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"
```

`cargo xtask compat`는 장부에 등록된 모든 테스트를 실행하고 [`compat/compat.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/compat.json)을 씁니다. `ported` 항목은 `cargo test`가 `ok`로 보고한 경우에만 통과로 집계됩니다. JVM에서만 의미가 있는 테스트(순수 리플렉션, 클래스 로딩, Java 직렬화)는 한 줄짜리 사유와 함께 `not-applicable`로 표시하며, 별도로 집계하고 통과로 세지 않습니다.

**전체 테스트 수.** "업스트림 테스트"는 모듈 테스트 소스에 있는 모든 `@Test`, `@ParameterizedTest`, `@TestFactory`를 셉니다(Spring Framework는 `@RepeatedTest`도 셉니다). 기준은 [`compat/totals.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/totals.json)에 기록된 고정된 업스트림 체크아웃입니다: Spring Framework `v7.0.11`, Spring Boot `3a36e91f`, Spring Security `00d5006`, Spring Data JPA `e95dca8`, Spring Data Commons `4.2.0`, Thymeleaf `d9b7d84`.

요약: Spring Framework 22개 모듈 전체에서 업스트림 테스트 <Fact k="ledger.framework.total" />개 중 <Fact k="ledger.framework.passing" />개가 포팅되어 통과하며(<Fact k="ledger.framework.pct" :digits="1" />%), <Fact k="ledger.framework.failing" />개는 실패, <Fact k="ledger.framework.na" />개는 해당 없음으로 표시되어 있습니다. Spring Boot, Spring Data, Spring Security, Thymeleaf의 장부 행은 업스트림 테스트 <Fact k="ledger.other.total" />개를 더하며, 커밋된 스냅샷 기준으로 그중 지금까지 포팅된 것은 <Fact k="ledger.other.passing" />개입니다.

<LedgerTable />

::: info 스냅샷
`compat.json`은 `cargo xtask compat`로 다시 생성됩니다. `cargo xtask compat --check`는 이 파일이 오래되었거나, 매핑된 테스트가 없거나 실패하거나 무시(ignored)된 경우 실패합니다. 이 페이지는 빌드 시점에 `main`에 커밋된 스냅샷을 보여 줍니다.
:::

## 차이 노트 {#gaps}

포팅 중에 Rust 크레이트에 없거나 다르게 구현된 동작은 모듈별로 [`docs/compat/`](https://github.com/rlaope/spring-ultrafast/tree/main/docs/compat)에 기록합니다. 각 항목에는 업스트림 테스트 이름, Spring이 검증하는 내용, 빠져 있는 부분이 적혀 있습니다. 표의 행은 영역 단위의 차이, 또는 업스트림보다 적은 단언(assertion)으로 포팅된 테스트를 설명합니다.

<GapsTable />

모듈에 의존하기 전에 이 노트를 먼저 읽으세요. 포팅 비율이 높다는 것은 포팅된 테스트가 통과한다는 뜻이지, 모듈에 차이가 없다는 뜻이 아닙니다. Spring Security, Spring Data JPA, ORM, Thymeleaf의 경우 노트에서 어떤 부분이 의도적인 설계 차이인지도 설명합니다(예를 들어 `ultrafast-orm`은 지연 로딩 프록시를 가진 JPA 프로바이더가 아니라 SQL 중심의 매퍼입니다).

## 애플리케이션 코퍼스 {#corpus}

[`corpus/apps.toml`](https://github.com/rlaope/spring-ultrafast/blob/main/corpus/apps.toml)은 실행 가능한 업스트림 프로젝트 <Fact k="corpus.total" />개를 전체 Git 커밋 단위로 고정합니다. PetClinic과 RealWorld drop-in 대상, PetClinic REST 변형, 그리고 완전한 Spring 가이드 애플리케이션들이 포함됩니다. 이 프로젝트들은 Maven과 Gradle, Java 17과 25, Boot 3.x와 4.x, 그리고 MVC, WebFlux, Data JPA/REST, Security, Thymeleaf, Actuator, 메시징, 캐싱, 생성된 SOAP 코드를 다룹니다. 저장소에는 이들의 코드를 포함(vendor)하지 않습니다.

`cargo xtask corpus`는 고정된 커밋을 각각 가져와 변경하지 않은 체크아웃을 분석하고 [`corpus/dashboard.md`](https://github.com/rlaope/spring-ultrafast/blob/main/corpus/dashboard.md)를 다시 생성합니다. 단계는 다음과 같습니다.

1. **Java 프론트엔드**: 프로젝트의 실제 컴파일 클래스패스를 기준으로 `src/main/java`를 해석합니다. 변환이 아니라 속성 분석을 측정하는 단계입니다.
2. **네이티브 검사**: 이를 지원하는 `ultrafast` 실행 파일이 있을 때 `ultrafast build --check-only`를 실행합니다. 지원되지 않는 심볼은 코퍼스 전체에 걸쳐 집계합니다.
3. **HTTP 스모크**: 네이티브 검사를 통과하고 스모크 URL이 있는 앱에 대해 네이티브 바이너리와 Java jar를 빌드하고 원시 응답을 비교합니다.

현재 스냅샷: 측정한 앱 <Fact k="corpus.total" />개 · Java 프론트엔드 해석 성공 <Fact k="corpus.frontendResolved" />개 · 프론트엔드 오류 <Fact k="corpus.frontendError" />개 · 네이티브 검사 통과 <Fact k="corpus.nativePassed" />개 · 스모크 일치 <Fact k="corpus.smokeMatched" />개.

<CorpusTable />

코퍼스 러너는 업스트림의 빌드 로직을 실행합니다. 검토된 고정 커밋에 대해서만, 배포 자격 증명 없이, 격리된 환경에서 실행하세요. 명령이 성공했다는 것은 보고서가 작성되었다는 뜻일 뿐, 애플리케이션이 통과했다는 뜻이 아닙니다.

<p class="uf-source">출처: <code>compat/README.md</code>, <code>compat/compat.json</code>, <code>compat/totals.json</code>, <code>docs/compat/gaps-*.md</code>, <code>corpus/README.md</code>, <code>corpus/dashboard.json</code>.</p>
