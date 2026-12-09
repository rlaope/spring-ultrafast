# Ultrafast Maven plugin

`io.github.rlaope:ultrafast-maven-plugin` builds an executable from the project's original Java sources and resources. The output is `target/<artifactId>` (`.exe` on Windows), and the same executable is attached as the `ultrafast` classifier ZIP. Ordinary Maven dependencies and the ordinary JAR remain unchanged.

The `package` and `repackage` goals bind to `package` when named by an execution. PetClinic already has a `build-info` execution: the compatible goal writes Maven build metadata and performs native packaging. This is why its POM needs only the plugin coordinate swap. Maven does not automatically bind a goal from a bare plugin declaration; other POMs need an existing compatible execution or an explicit goal invocation. With no earlier execution, run `./mvnw package io.github.rlaope:ultrafast-maven-plugin:0.0.1:package`.

For checkout builds, point `ULTRAFAST` (or `-Dultrafast.executable=/absolute/path`) at the locally built CLI. Otherwise the plugin searches `PATH`, then uses Cargo to install the matching `ultrafast-cli` crate version from crates.io into `target/ultrafast/`. The automatic install is a release path; local integration tests install the plugin and use a checkout CLI. `-Dultrafast.mainClass=example.Main` can disambiguate multiple main classes. The Maven integration rejects compile-only dependencies while the CLI has only one explicit classpath argument, rather than letting them activate runtime configuration.

`bash plugins/maven/test.sh` builds, installs and exercises the real plugin with a small JVM/native fixture. PetClinic is a separate end-to-end gate (`difftest/petclinic/run.sh --dropin`); a passing Maven fixture alone does not show that the app links or that its HTTP behavior matches.
