---
title: ultrafast CLI
description: ultrafast new、ultrafast migrate 和 ultrafast build --check-only。
---

# ultrafast CLI {#cli}

`ultrafast` 命令有三个子命令：

| 命令 | 作用 | 适用场景 |
|---|---|---|
| `ultrafast new` | 生成一个独立的 Rust 起步项目 | 基于运行时开发 Rust 应用 |
| `ultrafast migrate` | 把 Java 源码转换为 Rust 起点和一份待审查清单 | 在工具辅助下，把 Java 应用手工移植到 Rust |
| `ultrafast build` | 对 Java 项目做符号解析、检查降级并生成 Rust | 找出是什么阻碍了你的应用进行 drop-in 构建 |

从仓库安装（需要 Rust 1.88 或更高版本）：

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
```

## ultrafast new {#new}

```sh
ultrafast new hello-app
ultrafast new inventory-app --deps web,jdbc,tx
ultrafast new --help
```

- 名称长度为 1–64 个字符：以小写 ASCII 字母开头，后跟小写字母、数字、`-` 或 `_`。Rust 关键字和保留名称会被拒绝。
- 该命令绝不会写入已存在的路径，即使是空目录也不行。
- 起步项目始终启用 `context` 和 `webmvc` 这两个 feature。`--deps` 可以添加更多；`--help` 会列出可用名称。选择 `jdbc` 或 `tx` 只是让对应的 API 可用，并不会启动或配置数据库。
- 项目依赖于固定在某个 Git 修订版本上的门面 crate。若要基于本地检出构建，请传入门面 crate 的目录，而不是工作区根目录：

```sh
ultrafast new local-app --deps web,jdbc,tx \
  --ultrafast-path /path/to/spring-ultrafast/crates/ultrafast
```

## ultrafast migrate {#migrate}

```sh
ultrafast migrate /path/to/java-project --out /path/to/migrated-app
cargo check --manifest-path /path/to/migrated-app/Cargo.toml
```

输入可以是 Maven 或 Gradle 项目根目录、`src/main`、`src/main/java`，或者一个普通的 Java 源码目录。输出是一个独立的 Rust 2024 库包。`migrate` 会转换它能识别的内容：record 和字段、JPA 实体、使用字面量路由的 MVC 控制器、使用构造器注入的构造型组件、`@Transactional`、Spring Data 仓库接口、常用的 Lombok 注解，以及 `application*.properties`/`.yml` 文件（逐字节复制）。

其余内容都会成为 `MIGRATION_TODO.md` 中的一项，附带 Java 文件、行号和原始代码片段。未移植的方法返回 `MigrationError::Unported`，在注册了生成的控制器增强（controller advice）之后，会以 HTTP 501 响应。`migrate` 产出的是手工移植的起点，并不声称行为一致。[完整转换表](https://github.com/rlaope/spring-ultrafast/blob/main/docs/migrate.md#what-is-converted)列出了每一项的限制。

::: tip migrate 与构建插件是两条不同的路径
`migrate` 产出的 Rust 源码此后归你所有，由你自行编辑。而构建插件始终以 Java 源码作为唯一的事实来源，每次构建都会重新生成 Rust。
:::

## ultrafast build --check-only {#check-only}

`ultrafast build` 是 Maven 和 Gradle 插件将来会调用的命令。`--check-only` 会在生成输出或运行 Cargo 之前停下：它解析项目真实的编译 classpath，用 javac 对每个源文件做符号解析，校验降级过程，并报告发现的所有阻碍项。

```sh
cargo build --locked -p ultrafast-cli --bin ultrafast
./target/debug/ultrafast build --java /path/to/app --check-only --report report.json
./target/debug/ultrafast build --java /path/to/app --java-release 25 --check-only
```

| 选项 | 含义 |
|---|---|
| `--java <ROOT>` | 包含 `src/main/java` 的项目根目录 |
| `--check-only` | 只做符号解析和降级校验；不写出任何输出，也不编译 Rust |
| `--report <FILE>` | 写出机器可读的不支持特性列表（与 `--check-only` 一起使用） |
| `--java-release <N>` | Java 源码版本，17 到 25（默认 17） |
| `--classpath <FILE>` | 由调用方构建插件提供的 classpath 文件；未提供时会运行项目的 Maven 或 Gradle wrapper |
| `--mappings <DIR>` | 受信任的映射目录（可重复指定） |
| `--adapter-crate <NAME=DIR>` | 受信任的适配器 crate 源码（可重复指定） |
| `--main-class <CLASS>` | 项目有多个主类时，指定其中一个 |

不使用 `--check-only` 时，用 `--out <DIR>` 指定生成的工作区（默认为 `target/ultrafast/gen`）。

::: warning wrapper 会被执行
为了解析 classpath，`ultrafast build` 会运行项目自带的 Maven 或 Gradle wrapper。只应对你信任的项目运行它。
:::

仓库中保存了两个固定版本、未经修改的上游应用的 check-only 报告。由于仍有缺少映射的外部符号，这两条命令都会以非零状态退出：

<CheckOnlyTable />

报告中每个未映射的键都附带源码位置和一个预填好的 issue 链接。这些计数就是映射注册表的工作清单。仅仅通过 check-only 并不等于完成构建：生成的工作区还需要基于真实的适配器编译通过，二进制还需要在差分测试中与 JVM 表现一致。

<p class="uf-source">来源：<code>docs/getting-started.md</code>, <code>docs/migrate.md</code>, <code>crates/ultrafast-cli/src/build/mod.rs</code>, <code>crates/ultrafast-cli/src/new/mod.rs</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
