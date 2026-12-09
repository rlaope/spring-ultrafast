---
title: 벤치마크
description: 커밋된 PetClinic 벤치마크 결과를 측정 조건 및 주의 사항과 함께 보여 줍니다.
---

# 벤치마크 {#benchmarks}

이 페이지는 [`bench/results/`](https://github.com/rlaope/spring-ultrafast/tree/main/bench/results)에 커밋된 수치만 보여 줍니다. 표는 사이트를 빌드할 때, `bench/report.py`가 커밋된 요약을 만들 때 사용하는 것과 같은 원시 JSON으로 계산합니다. 이 페이지와 요약이 서로 다르다면 요약이 맞습니다.

::: danger 수치를 인용하기 전에 읽어 주세요
- **Rust 측 대상은 수작업으로 작성한 포트입니다.** 아래의 "spring-ultrafast" 수치는 모두 빌드 플러그인이 만든 바이너리가 아니라, PetClinic을 손으로 Rust에 포팅한 [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic)을 측정한 것입니다. 시작 시간 <Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms와 유휴 메모리 <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB는 그 포트를 측정한 값입니다.
- **스타터 측정은 부하가 걸린 호스트에서 한 번만 수행했습니다.** 반복은 한 번뿐이며, 모든 측정 단계가 조용하지 않은 호스트에서 시작되었습니다.
- **처리량과 지연 시간은 두 측정 모두에서 신뢰할 수 없습니다.** 성능 주장이 아니라 "노이즈가 있는 머신에서 한 번 측정한 값"으로만 사용하세요.
:::

## 비교 대상 {#targets}

같은 애플리케이션인 커밋 `1a87d2987d`의 [Spring PetClinic](https://github.com/spring-projects/spring-petclinic)을 다음 대상에서 실행합니다.

| 대상 | 실행되는 것 |
|---|---|
| Spring Boot JVM | 수정하지 않은 Java PetClinic(Spring Boot 4.2), `java -jar`, JVM 기본 설정 |
| JVM + 가상 스레드 | 같은 jar에 `--spring.threads.virtual.enabled=true` 적용 |
| GraalVM 네이티브 | 같은 소스를 `./mvnw -Pnative native:compile`로 빌드 |
| spring-ultrafast (수작업 포트) | `apps/petclinic`, `cargo build --release` |
| JVM + Ultrafast 스타터 | 수정하지 않은 PetClinic에 스타터 의존성과 `--enable-native-access=ALL-UNNAMED` 추가(두 번째 측정에만 해당) |

수작업 포트는 같은 요청에 같은 방식으로 응답합니다. `difftest/petclinic/run.sh`는 Java 애플리케이션과 Rust 애플리케이션 사이에서 요청 <Fact k="difftest.petclinic" />개를 비교하며, 차이가 없다고 보고합니다. 이 테스트는 CI가 아니라 로컬에서 실행합니다.

## 측정 1: 4개 대상, 3회 반복 {#hand-port-run}

시작: <Fact k="bench.hand.started" />. 값은 <Fact k="bench.hand.repeats" />회 반복의 중앙값입니다. ⚠는 반복 간 편차가 5 %를 넘는 경우를 표시하며, 그 편차를 함께 보여 줍니다.

<BenchTable run="hand" />

측정 조건:

- 호스트: <Fact k="bench.hand.host" />. 서버, 데이터베이스, 부하 생성기가 같은 머신에서 실행되었습니다.
- Rust: <Fact k="bench.hand.rustc" />, Cargo 기본값의 release 프로파일. JVM 대상: OpenJDK <Fact k="bench.hand.java" />, JVM 플래그 없음. 네이티브 이미지는 JDK 25용 GraalVM CE로 빌드했으므로 JVM 대상과 네이티브 대상은 서로 다른 JDK를 사용합니다.
- 같은 머신의 PostgreSQL 17, 모든 대상에서 커넥션 풀 크기 <Fact k="bench.hand.poolSize" />. 각 대상을 측정하기 전에 데이터베이스를 새로 만들었습니다.
- 시작 시간: 프로세스 시작부터 `/`에 대한 첫 HTTP 200까지, 반복마다 <Fact k="bench.hand.startupRuns" />회 실행한 `hyperfine` 중앙값. 프로브 자체의 오버헤드(프로세스 생성 1회, 2 ms 간격 폴링)는 모든 대상에서 같습니다.
- 부하: `oha`, 커넥션 <Fact k="bench.hand.connections" />개, 실행마다 <Fact k="bench.hand.durationS" /> s. 그 전에 엔드포인트마다 JIT가 핫 패스를 컴파일할 수 있도록 <Fact k="bench.hand.warmupS" /> s 워밍업.
- 커밋: spring-ultrafast <Fact k="bench.hand.commit" />, PetClinic <Fact k="bench.hand.petclinicCommit" />.
- 호스트 노이즈: 측정 단계 <Fact k="bench.hand.phases" />개 중 <Fact k="bench.hand.noisy" />개는 조용한 호스트를 기다리다 시간 초과된 뒤에 시작되었습니다.

시작 시간과 메모리 수치는 대상 간에 한 자릿수(order of magnitude) 이상 차이가 나므로, 편차가 있더라도 비교 자체는 유효합니다. 다만 정확한 숫자까지 믿을 수는 없습니다. Rust 실행 파일은 템플릿을 내장하고 `static/`은 디스크에서 제공하며, jar와 네이티브 이미지는 정적 파일을 내장합니다.

<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-startup.svg" alt="첫 HTTP 200까지의 시작 시간, 3회 반복의 중앙값">
<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-rss-idle.svg" alt="시작 후 유휴 RSS, 3회 반복의 중앙값">

## 측정 2: JVM 스타터 포함 {#starter-run}

시작: <Fact k="bench.starter.started" />. **반복 1회**: 편차를 추정할 수 없으며, 측정 단계 <Fact k="bench.starter.phases" />개 중 <Fact k="bench.starter.noisy" />개가 조용하지 않은 호스트에서 시작되었습니다(다른 빌드가 컴파일 중이었습니다). 부하 측정은 <Fact k="bench.starter.warmupS" /> s 워밍업 후 <Fact k="bench.starter.durationS" /> s 동안 진행했고, 시작 시간은 <Fact k="bench.starter.startupRuns" />회 실행으로 측정했습니다. 커밋 <Fact k="bench.starter.commit" />.

<BenchTable run="starter" throughput />

이 측정이 보여 주는 것과 보여 주지 않는 것:

- 스타터를 적용해도 애플리케이션은 JVM 애플리케이션처럼 시작하고 메모리를 사용합니다. 이번 측정에서 시작 시간과 RSS는 일반 JVM 대상과 같은 범위였습니다.
- `GET /vets`의 처리량 행은 두 측정 모두에서 같은 조건의 비교가 아닙니다. Java PetClinic은 이 결과를 `@Cacheable("vets")`로 캐시하지만, 수작업 포트는 요청마다 PostgreSQL에 쿼리합니다.
- 처리량 행은 노이즈가 있는 단일 샘플로 취급하세요. 결론을 내리기 전에 유휴 상태의 호스트에서 `SKIP_BUILD=1 bench/run.sh`를 다시 실행하세요.

## 처리량과 지연 시간 {#throughput}

두 요약에는 `GET /vets`(JSON), `GET /owners?lastName=`(데이터베이스에서 가져온 HTML), `GET /`(HTML, 데이터베이스 없음)에 대해 최대 처리율의 초당 요청 수와, 최대 처리율 및 고정 1000 req/s에서의 p50/p99 지연 시간도 기록되어 있습니다. 이 값들은 신뢰할 수 없습니다.

- 두 측정 모두 진행되는 동안 다른 빌드 세션이 컴파일 중이었습니다.
- 3회 반복 측정에서 처리량과 지연 시간 값 대부분이 반복 간에 5 % 넘게 달라졌고, 일부는 1000 % 넘게 달라졌습니다.
- 최대 처리율에서는 부하 생성기가 서버와 CPU를 나눠 씁니다.

이 값들은 반복별 값 및 노이즈 로그와 함께 커밋된 요약([측정 1](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-08-apple-m4-pro-14c.md), [측정 2](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md))에 들어 있습니다. 정상 상태의 처리량 차이가 시작 시간과 메모리보다 작은 이유는 [동작 원리](./how-it-works.md#performance)를 참고하세요.

## 재현하기 {#reproduce}

```sh
bench/run.sh                 # builds everything, 3 repeats, about 2 h with quiet waits
SKIP_BUILD=1 bench/run.sh    # reuse target/bench and target/release builds
python3 bench/report.py bench/results/<stem>.json   # regenerate the summary and charts
```

필요한 것: JDK, Maven Central 접근, 네이티브 대상용 GraalVM CE, 로컬 PostgreSQL, `hyperfine`, `oha`. 이 하니스는 Docker를 사용하지 않으며, CI에서는 실행하지 않습니다. 측정 방법의 자세한 내용: [`docs/benchmarks.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/benchmarks.md), [`bench/README.md`](https://github.com/rlaope/spring-ultrafast/blob/main/bench/README.md).

<p class="uf-source">출처: <code>bench/results/2026-12-08-apple-m4-pro-14c.{json,md}</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.{json,md}</code>, <code>docs/benchmarks.md</code>.</p>
