---
title: Overview
description: spring-ultrafast builds unchanged Spring Boot applications as native Rust binaries. This page states the goal, the two adoption paths and what works today.
---

# Overview {#overview}

<img class="uf-banner" src="/banner-light.svg" alt="spring-ultrafast: the Spring leaf with a Rust gear rs badge">

spring-ultrafast aims to build an existing Spring Boot application, with its Java sources unchanged, into a native Rust binary that answers HTTP requests the same way. The build file changes by one line:

```diff
# Maven plugin (then mvn package)
- spring-boot-maven-plugin
+ io.github.rlaope:ultrafast-maven-plugin

# Gradle plugin ID (then ./gradlew build)
- org.springframework.boot
+ io.github.rlaope.ultrafast
```

The Java sources, `application.yml`, templates and SQL scripts stay as they are. The target is Rust-level startup and memory use without rewriting the application.

::: warning The plugins are under construction
The swap above describes the target build. It is not yet an installation path: the Maven and Gradle plugins are being developed on `main` and have not been published. The benchmark numbers on this site come from a hand-written Rust port of PetClinic, not from a translated application.
:::

## Two ways in {#two-ways-in}

| | JVM starter | Build plugin |
|---|---|---|
| What you change | Add one dependency, `io.github.rlaope:ultrafast-spring-boot-starter` | Swap the Boot build plugin for the Ultrafast plugin |
| What runs | Your application on the JVM. Hyper (Rust) owns the TCP listener and HTTP/1 parsing; Spring MVC, filters, Jackson and data access stay on the JVM. | A native executable generated from your Java sources. No JVM at run time. |
| Status | Experimental. Built from source as `0.1.0-SNAPSHOT`. | Under construction. `ultrafast build --check-only` analyzes real projects today. |
| Read more | [JVM starter](./getting-started/jvm-starter.md) | [How it works](./how-it-works.md), [the ultrafast CLI](./getting-started/cli.md) |

The starter is the entry step: it lets a team measure a Rust HTTP engine under an unchanged JVM application. The build plugin is the project's goal.

## Status {#status}

<div class="uf-status">
<div class="works">

#### Works today

- **Rust runtime for Spring Framework 7.** All 22 Framework modules are represented: 20 have partial Rust implementations and 2 are absorbed into compile-time macros. <Fact k="ledger.framework.passing" /> of <Fact k="ledger.framework.total" /> upstream Framework tests are ported and pass (<Fact k="ledger.framework.pct" :digits="1" />%).
- **PetClinic, hand-ported.** [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic) matches the Java original on <Fact k="difftest.petclinic" /> HTTP differential cases. The suite runs locally, not in CI.
- **JVM starter (experimental).** CI compares unchanged PetClinic with and without the starter.
- **Java front end.** `ultrafast build --check-only` attributes the unchanged PetClinic and RealWorld sources with 0 unresolved references and lists every external symbol that still has no Rust mapping.
- **Tools.** `ultrafast new` generates a Rust starter; `ultrafast migrate` produces a starting point and a review list from Java sources.

</div>
<div class="not-yet">

#### Not yet

- **The one-line plugin swap.** The Maven and Gradle plugins are not published.
- **A translated application.** No unchanged application has been built into a native binary yet. In the 30-app corpus, <Fact k="corpus.nativePassed" /> native checks have passed and <Fact k="corpus.smokeMatched" /> HTTP smoke comparisons have matched.
- **Ecosystem coverage.** Spring Boot, Spring Data, Spring Security and Thymeleaf have native runtime slices, but their ledger rows have few or no ported upstream tests so far.
- **Distribution.** The crates are not on crates.io.
- **Production use.** The project is pre-alpha.

</div>
</div>

The first public milestone is the unchanged Java PetClinic built with only the Maven plugin swapped, passing the same <Fact k="difftest.petclinic" /> differential cases. The [drop-in roadmap](https://github.com/rlaope/spring-ultrafast/blob/main/docs/dropin.md#roadmap-and-coverage) lists the later milestones.

## How correctness is measured {#correctness}

Behavior is checked against Spring itself, never against a description of it:

- **Upstream tests.** Spring's own JUnit tests are ported to Rust under their original names and recorded per module in a [compatibility ledger](./compatibility.md#ledger). Tests that only make sense on the JVM are recorded as not applicable, with a reason, and never counted as passed.
- **Differential HTTP tests.** The same requests go to a Java application and to its Rust counterpart, and the responses are compared. `difftest/run-hello.sh` sends <Fact k="difftest.hello" /> requests; the PetClinic suite sends <Fact k="difftest.petclinic" />.
- **JVM goldens.** The translator compiles Java probes with a real JDK, runs them, then compiles the generated Rust and compares stdout byte for byte.
- **Fail closed.** A construct the build cannot preserve stops the build with a `UF` diagnostic, the source location and a prefilled issue link. A binary that silently behaves differently is never produced. See [where translation stops](./how-it-works.md#limits).

## Where to go next {#next}

- [How it works](./how-it-works.md): what Spring does at startup, and how the build moves that work to compile time.
- [Module map](./module-map.md): each Spring module, its Rust crate, and the tests behind it.
- [Compatibility](./compatibility.md) and [Benchmarks](./benchmarks.md): the measured state.
- [Contributing](./contributing.md): add a mapping, report an unsupported API, port a Spring test.

<p class="uf-source">Sources: <code>README.md</code>, <code>docs/dropin.md</code>, <code>compat/compat.json</code>, <code>corpus/dashboard.json</code>, <code>difftest/</code>, <code>jvm/starter/README.md</code>.</p>
