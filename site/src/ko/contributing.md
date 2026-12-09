---
title: 기여하기
description: 지원되지 않는 Java API에 매핑을 추가하거나, 차이를 보고하거나, Spring 테스트를 호환성 장부에 포팅하는 방법을 설명합니다.
---

# 기여하기 {#contributing}

유용한 기여는 지원 범위의 빈틈을 메우고 그 결과가 Java와 일치함을 보여 주거나, 업스트림 Spring 테스트를 포팅해 Rust 런타임을 검증하는 것입니다. 프로젝트는 영어로 작성하고 논의합니다. 전체 가이드는 [`CONTRIBUTING.md`](https://github.com/rlaope/spring-ultrafast/blob/main/CONTRIBUTING.md)에 있습니다.

## 환경 준비 {#setup}

- Rust stable. 버전은 `rust-toolchain.toml`이 선택합니다. 최소 버전은 1.88, edition 2024입니다.
- 데이터베이스 테스트용 PostgreSQL 17. 테스트는 `DATABASE_URL`을 읽습니다.
- 테스트를 포팅하려면 추적 중인 버전의 업스트림 소스(Spring Framework `v7.0.11`)가 필요합니다.

풀 리퀘스트를 열기 전에 CI가 실행하는 것을 똑같이 실행하세요.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 지원되지 않는 API 보고 {#report}

빌드가 `UF` 진단과 함께 중단되면, 출력된 링크가 빌드가 알고 있는 정보로 미리 채워진 [지원되지 않는 Java API 이슈 양식](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml)을 엽니다. 양식에서 묻는 항목은 다음과 같습니다.

| 항목 | 예시 |
|---|---|
| 완전한 이름(fully qualified)의 Java 심볼 | `java.util.List#add(Object)`, 또는 언어 구문 |
| 라이브러리와 버전 | 의존성 좌표와 정확한 버전, 또는 Java 버전 |
| 샘플 코드 | 진단을 발생시키는 가장 작은 Java 예제 |
| UF 진단 코드 | `UF0001` |

제출하기 전에 미리 채워진 내용을 검토하고, 비밀 정보와 공개하면 안 되는 소스를 지우세요.

## 매핑 추가 {#mapping}

알 수 없는 외부 심볼이 있으면 빌드는 `UF0001`로 중단됩니다. 지원을 추가하는 방법은 다음과 같습니다.

1. **동작을 고정합니다.** 완전한 이름의 심볼과 오버로드, 라이브러리 버전, 최소 재현 코드를 기록합니다. 같은 케이스를 JVM에서 실행하거나, 그 동작을 정의하는 업스트림 테스트를 찾습니다.
2. **어댑터를 작성합니다.** 신뢰할 수 있는 런타임 크레이트에 Rust 함수를 둡니다. 이 함수는 문자열, 배열, 예외, 박싱에 변환기의 힙을 사용하고, Java 예외를 Rust panic이 아니라 `Err(heap.throw("java.lang.…"))`로 반환합니다.
3. **등록합니다.** `mappings/jdk/`, `mappings/spring/`, `mappings/libs/<library>/` 아래에 심볼, JVM 디스크립터, Rust 경로, 크레이트, 그리고 선택적으로 feature를 담은 TOML 항목을 추가합니다.

```toml
version = 1

[[mapping]]
kind = "method"
symbol = "java.lang.Math#abs(int)"
descriptor = "(I)I"
static = true
rust = "adapter_fixture::abs"
crate = "adapter-fixture"
feature = "math"
```

4. **증명합니다.** 오류 경로를 포함해 변환 결과를 JVM과 비교하는 변환 회귀 테스트를 추가합니다. 애플리케이션 동작이라면 HTTP 차등 테스트 케이스를 추가합니다. Spring 동작이라면 관련 업스트림 테스트를 장부에 포팅합니다(아래 참고).

빌드를 통과시키려고 자리만 채우는 매핑을 추가하거나 동작을 바꾸는 호출을 빼 버려서는 안 됩니다. 아직 동일한 동작을 보장할 수 없다면 빌드 오류를 그대로 두세요. 어댑터 계약(`kind`별 함수 시그니처, SAM 인터페이스, 애노테이션, 가상 슬롯)은 [`docs/design/mapping-registry.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md)에 정의되어 있습니다.

## Spring 테스트를 장부에 포팅 {#port-test}

1. **실제 테스트를 고릅니다.** 참조 모듈의 `src/test/java`에서 고릅니다. 해석 규칙, 오류 케이스, 순서, 경계 케이스처럼 동작을 정의하는 테스트가 좋습니다.
2. **원래 이름을 따릅니다.** `ClassName#methodName`을 snake case로 바꾸고 이중 밑줄로 이어 붙여, 크레이트의 `tests/` 디렉터리 아래 파일에 둡니다: `DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching` → `default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching`.
3. **기록합니다.** `compat/mapping/<spring-module>.toml`에 기록합니다.

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"
```

4. **적용할 수 없는 것을 표시합니다.** JVM 전용 테스트에는 `status = "not-applicable"`과 한 줄짜리 `reason`을 붙입니다.
5. **가짜 통과는 금지입니다.** 실행을 통과시키려고 테스트를 무시하거나 건너뛰지 말고, 커버되는 경로에 `assert!(true)`, `todo!()`, `unimplemented!()`를 쓰지 마세요. 포트가 업스트림보다 적게 단언한다면 빠진 단언을 `docs/compat/gaps-<module>.md`에 기록합니다.
6. **장부을 실행합니다.** `cargo xtask compat`는 장부에 등록된 모든 테스트를 실행하고 `compat/compat.json`을 갱신합니다. `cargo xtask compat --check`는 장부과 결과가 일치하지 않으면 실패합니다.

## 커밋 {#commits}

- [Conventional Commits](https://www.conventionalcommits.org/): `<type>(<scope>): <summary>` 형식을 따릅니다. 예: `test(beans): port DefaultListableBeanFactoryTests autowiring cases`.
- [Developer Certificate of Origin](https://developercertificate.org/)에 따라 모든 커밋에 서명(`git commit -s`)합니다.
- 기여물은 Apache License, Version 2.0으로 라이선스됩니다.

## 이 사이트 {#this-site}

문서는 [`site/`](https://github.com/rlaope/spring-ultrafast/tree/main/site)에 있으며 [VitePress](https://vitepress.dev/)로 빌드합니다. Spring 레퍼런스 문서는 Antora를 사용하므로 Antora를 먼저 검토했습니다. 하지만 Antora에는 언어 전환 기능이 내장되어 있지 않아서, 네 개 언어를 지원하려면 언어마다 사이트를 따로 두거나 버전 필드를 언어 용도로 전용해야 합니다. VitePress의 locales를 쓰면 내비게이션 트리 하나, 언어별 검색 인덱스 하나, 그리고 현재 페이지를 유지하는 언어 전환을 얻을 수 있습니다. 영어 페이지는 `site/src/`에 있고, 중국어 간체, 한국어, 일본어 페이지는 각각 `site/src/zh/`, `site/src/ko/`, `site/src/ja/`에 같은 구조로 있습니다. 수치는 페이지에 직접 입력하지 않습니다. `site/.vitepress/data/facts.data.ts`가 저장소의 데이터 파일에서 읽어 오므로 모든 언어가 같은 값을 보여 줍니다. 영어 페이지를 변경하면 같은 풀 리퀘스트에서 세 번역본에도 반영해야 합니다.

```sh
cd site
npm ci
npm run dev          # local preview
npm run build        # production build
npm run check-links  # fails on broken internal links
```

<p class="uf-source">출처: <code>CONTRIBUTING.md</code>, <code>docs/dropin.md</code>, <code>docs/design/mapping-registry.md</code>, <code>.github/ISSUE_TEMPLATE/unsupported-api.yml</code>, <code>compat/README.md</code>.</p>
