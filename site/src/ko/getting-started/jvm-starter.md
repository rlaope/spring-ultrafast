---
title: JVM 스타터
description: 기존 Spring Boot MVC 애플리케이션에 의존성 하나를 추가해, 애플리케이션은 JVM에 둔 채 Hyper(Rust)로 HTTP를 처리합니다.
---

# JVM 스타터 {#jvm-starter}

스타터는 첫 단계입니다. 애플리케이션은 변경 없이 계속 JVM에서 실행됩니다. 바뀌는 것은 HTTP 엔진뿐입니다. Hyper(Rust)가 외부에 노출되는 TCP 리스너, HTTP/1 요청 파싱, keep-alive, 응답 프레이밍을 맡습니다. Tomcat `ProtocolHandler`가 Java의 Foreign Function & Memory API로 Rust 라이브러리를 호출하고, 파싱된 요청·응답 교환을 하나씩 Tomcat의 Coyote 어댑터에 넘깁니다. 서블릿 컨텍스트, Spring MVC, 필터, 세션, 오류 페이지, Jackson, 데이터 접근은 JVM에 그대로 남습니다. HTTP 프록시도, 두 번째 리스너도 없습니다.

::: warning 실험 단계
스타터는 이 접근 방식을 측정하기 위한 스파이크(spike)입니다. 프로덕션 커넥터로 사용하지 마세요. 빌드 플러그인이라는 목표와는 별개이며, 애플리케이션에는 여전히 JVM이 필요합니다.
:::

## 요구 사항 {#requirements}

- Tomcat 위에서 동작하는 Spring Boot 4.2 MVC 애플리케이션(어댑터는 Boot 4.2와 그 Tomcat 11.0.27 의존성을 대상으로 합니다).
- 애플리케이션 실행용 JDK 22 이상(JDK 26으로 테스트했습니다).
- macOS 또는 Linux. 스타터는 실제로 실행할 운영체제와 아키텍처에서 빌드하세요. Maven 빌드가 네이티브 라이브러리를 컴파일하고 패키징합니다. 결과 jar를 사용하는 애플리케이션에는 Rust가 필요하지 않습니다.

## 설치 {#install}

스타터는 Maven Central에 배포되지 않았습니다. 체크아웃에서 스냅샷을 빌드해 설치합니다.

```sh
git clone https://github.com/rlaope/spring-ultrafast.git
cd spring-ultrafast
jvm/starter/mvnw -f jvm/starter/pom.xml install
```

## 사용 {#use}

애플리케이션에 의존성 하나를 추가합니다. Spring Boot Maven 플러그인과 Java 소스는 그대로 둡니다.

```xml
<dependency>
  <groupId>io.github.rlaope</groupId>
  <artifactId>ultrafast-spring-boot-starter</artifactId>
  <version>0.1.0-SNAPSHOT</version>
</dependency>
```

패키징된 jar를 실행할 때 FFM 접근을 허용합니다.

```sh
java --enable-native-access=ALL-UNNAMED -jar app.jar
```

로그에 `Ultrafast Hyper HTTP/1 listener started`가 찍히면 커넥터가 동작하는 것입니다. 네이티브 라이브러리가 없으면 시작에 실패하며, Tomcat의 Java 전송 계층으로 대체(fallback)되지 않습니다.

## 제약 사항 {#limits}

- 브리지는 동기 방식이며 요청 본문과 응답 본문 전체를 버퍼링합니다(요청 10 MiB, 응답 프레임 16 MiB 제한).
- TLS, HTTP/2, HTTP 압축, 추가 커넥터, 사용자 정의 전송 프로토콜은 시작 시점에 거부됩니다.
- 서블릿 비동기 및 논블로킹 I/O, 프로토콜 업그레이드, 트레일러, 스트리밍은 지원되지 않습니다.
- Hyper와 Tomcat의 전송 계층 제한과 와이어 수준 오류 응답은 서로 호환되지 않습니다.
- JSON은 여전히 Jackson이 생성합니다. 스타터가 이를 대체하지는 않습니다.

## PetClinic으로 검증 {#verify}

`jvm/starter/difftest-petclinic.sh`는 한쪽에는 표준 애플리케이션을, 다른 쪽에는 같은 애플리케이션에 스타터를 더한 것을 두고 PetClinic 차등 테스트 묶음을 실행합니다. 복사한 `src/`가 여전히 참조 버전과 일치하는지, 그리고 오른쪽 로그에 Hyper 리스너 줄이 있는지 확인합니다. `JVM starter` CI 워크플로가 Linux에서 PostgreSQL 17을 대상으로 이 스크립트를 실행합니다.

```sh
export JAVA_HOME=/path/to/jdk-26
export PETCLINIC_REF=/path/to/spring-petclinic   # pinned revision 1a87d2987d
export DATABASE_URL=postgresql://user:password@127.0.0.1:5432/postgres
bash jvm/starter/difftest-petclinic.sh
```

`DATABASE_URL`은 데이터베이스를 만들고 삭제할 수 있는 역할(role)을 가진, 버려도 되는 PostgreSQL 17 인스턴스를 가리켜야 합니다. 테스트 묶음은 `uf_petclinic_java`와 `uf_petclinic_rust`를 다시 생성합니다.

시작 시간, 메모리, 처리량에 대한 측정 결과는 [벤치마크 페이지의 스타터 측정](../benchmarks.md#starter-run)을 참고하세요. 노이즈가 있는 단 한 번의 측정입니다.

<p class="uf-source">출처: <code>jvm/starter/README.md</code>, <code>jvm/starter/pom.xml</code>, <code>.github/workflows/starter.yml</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md</code>.</p>
