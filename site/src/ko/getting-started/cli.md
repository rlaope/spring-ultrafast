---
title: ultrafast CLI
description: ultrafast new, ultrafast migrate, ultrafast build --check-only 사용법을 설명합니다.
---

# ultrafast CLI {#cli}

`ultrafast` 명령에는 세 가지 하위 명령이 있습니다.

| 명령 | 하는 일 | 사용 목적 |
|---|---|---|
| `ultrafast new` | 독립 실행형 Rust 스타터 프로젝트를 생성 | 런타임 위에서 Rust 애플리케이션 시작하기 |
| `ultrafast migrate` | Java 소스를 Rust 출발점 코드와 검토 목록으로 변환 | 도움을 받아 Java 애플리케이션을 손으로 Rust에 포팅하기 |
| `ultrafast build` | Java 프로젝트를 속성 분석하고, lowering을 검사하고, Rust를 생성 | 애플리케이션의 drop-in 빌드를 막는 요소 파악하기 |

저장소에서 설치합니다(Rust 1.88 이상).

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
```

## ultrafast new {#new}

```sh
ultrafast new hello-app
ultrafast new inventory-app --deps web,jdbc,tx
ultrafast new --help
```

- 이름은 1–64자입니다. 소문자 ASCII 문자로 시작하고, 그 뒤에는 소문자, 숫자, `-`, `_`만 올 수 있습니다. Rust 키워드와 예약된 이름은 거부됩니다.
- 이 명령은 이미 존재하는 경로에는 절대 쓰지 않습니다. 빈 디렉터리라도 마찬가지입니다.
- 스타터는 항상 `context`와 `webmvc` feature를 켭니다. `--deps`로 더 추가할 수 있고, `--help`로 이름 목록을 볼 수 있습니다. `jdbc`나 `tx`를 선택하면 해당 API를 쓸 수 있게 될 뿐, 데이터베이스를 시작하거나 설정하지는 않습니다.
- 프로젝트는 고정된 Git 리비전의 파사드에 의존합니다. 로컬 체크아웃을 대상으로 빌드하려면 워크스페이스 루트가 아니라 파사드 크레이트 디렉터리를 넘기세요.

```sh
ultrafast new local-app --deps web,jdbc,tx \
  --ultrafast-path /path/to/spring-ultrafast/crates/ultrafast
```

## ultrafast migrate {#migrate}

```sh
ultrafast migrate /path/to/java-project --out /path/to/migrated-app
cargo check --manifest-path /path/to/migrated-app/Cargo.toml
```

입력은 Maven 또는 Gradle 루트, `src/main`, `src/main/java`, 또는 일반 Java 소스 디렉터리일 수 있습니다. 출력은 독립 실행형 Rust 2024 라이브러리 패키지입니다. `migrate`는 인식할 수 있는 것을 변환합니다: record와 필드, JPA 엔티티, 리터럴 라우트를 쓰는 MVC 컨트롤러, 생성자 주입을 쓰는 스테레오타입, `@Transactional`, Spring Data 리포지토리 인터페이스, 자주 쓰는 Lombok 애노테이션, `application*.properties`/`.yml` 파일(바이트 단위로 그대로 복사).

나머지는 모두 Java 파일, 줄 번호, 원본 코드 조각과 함께 `MIGRATION_TODO.md`의 항목이 됩니다. 포팅되지 않은 메서드는 `MigrationError::Unported`를 반환하며, 생성된 컨트롤러 어드바이스를 등록하면 HTTP 501로 응답합니다. `migrate`는 수작업 포팅을 위한 출발점을 만들 뿐이며, 동작이 동일하다고 주장하지 않습니다. [전체 변환표](https://github.com/rlaope/spring-ultrafast/blob/main/docs/migrate.md#what-is-converted)에 각 행의 한계가 정리되어 있습니다.

::: tip migrate와 빌드 플러그인은 서로 다른 경로입니다
`migrate`는 이후 여러분이 소유하고 수정하는 Rust 소스를 만듭니다. 빌드 플러그인은 Java 소스를 유일한 기준(source of truth)으로 남겨 두고, 빌드할 때마다 Rust를 다시 생성합니다.
:::

## ultrafast build --check-only {#check-only}

`ultrafast build`는 Maven 및 Gradle 플러그인이 호출하게 될 명령입니다. `--check-only`는 출력을 생성하거나 Cargo를 실행하기 전에 멈춥니다. 프로젝트의 실제 컴파일 클래스패스를 해석하고, 모든 소스를 javac로 속성 분석하고, lowering을 검증한 다음, 발견한 모든 차단 요소를 보고합니다.

```sh
cargo build --locked -p ultrafast-cli --bin ultrafast
./target/debug/ultrafast build --java /path/to/app --check-only --report report.json
./target/debug/ultrafast build --java /path/to/app --java-release 25 --check-only
```

| 옵션 | 의미 |
|---|---|
| `--java <ROOT>` | `src/main/java`를 포함하는 프로젝트 루트 |
| `--check-only` | 속성 분석과 lowering 검증만 수행. 출력을 쓰지 않고 Rust를 컴파일하지 않음 |
| `--report <FILE>` | 지원되지 않는 기능 목록을 기계가 읽을 수 있는 형식으로 기록(`--check-only`와 함께 사용) |
| `--java-release <N>` | Java 소스 릴리스, 17–25(기본값 17) |
| `--classpath <FILE>` | 호출한 빌드 플러그인이 넘겨준 클래스패스 파일. 없으면 프로젝트의 Maven 또는 Gradle 래퍼를 실행 |
| `--mappings <DIR>` | 신뢰할 수 있는 매핑 디렉터리(여러 번 지정 가능) |
| `--adapter-crate <NAME=DIR>` | 신뢰할 수 있는 어댑터 크레이트 소스(여러 번 지정 가능) |
| `--main-class <CLASS>` | 프로젝트에 메인 클래스가 여러 개일 때 사용할 메인 클래스 |

`--check-only` 없이 실행하면 `--out <DIR>`로 생성할 워크스페이스 위치를 정합니다(기본값 `target/ultrafast/gen`).

::: warning 래퍼가 실행됩니다
클래스패스를 해석하기 위해 `ultrafast build`는 프로젝트 자체의 Maven 또는 Gradle 래퍼를 실행합니다. 신뢰할 수 있는 프로젝트에서만 실행하세요.
:::

저장소에는 고정된, 변경하지 않은 업스트림 애플리케이션 두 개에 대한 check-only 보고서가 있습니다. 매핑이 없는 외부 심볼이 남아 있기 때문에 두 명령 모두 0이 아닌 종료 코드로 끝납니다.

<CheckOnlyTable />

보고서의 매핑되지 않은 키마다 소스 위치와 미리 채워진 이슈 링크가 붙어 있습니다. 이 개수가 매핑 레지스트리의 작업 목록입니다. check-only 통과만으로는 빌드가 아닙니다. 생성된 워크스페이스가 실제 어댑터에 대해 컴파일되어야 하고, 바이너리가 차등 테스트에서 JVM과 일치해야 합니다.

<p class="uf-source">출처: <code>docs/getting-started.md</code>, <code>docs/migrate.md</code>, <code>crates/ultrafast-cli/src/build/mod.rs</code>, <code>crates/ultrafast-cli/src/new/mod.rs</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
