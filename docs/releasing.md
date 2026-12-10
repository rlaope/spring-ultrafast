# Releasing spring-ultrafast

The release workflow is configured, but **do not tag this revision**. The GitHub
repository has no publishing secrets configured, and Rust packages do not yet
pass the complete crates.io dry-run. The coordinates below describe the intended
publications, not working public installations. Use the [checkout instructions](../README.md#getting-started).

| Destination | Release artifacts |
| --- | --- |
| crates.io | All publishable Cargo workspace packages, including `ultrafast-cli` (the `ultrafast` executable) and the runtime libraries. Examples, the PetClinic hand port, `xtask`, and benchmark/differential runners are private. |
| Maven Central | `io.github.rlaope:ultrafast-maven-plugin` (currently `0.0.1`) and `io.github.rlaope:ultrafast-spring-boot-starter` (currently `0.1.0-SNAPSHOT`; not a release version). |
| Gradle Plugin Portal | Plugin ID `io.github.rlaope.ultrafast`, currently `4.1.2`; the plugin marker points to implementation `io.github.rlaope:ultrafast-gradle-plugin`. |

The tag workflow builds the starter's bundled native library on Linux x86-64.
That starter JAR is not a portable all-platform native distribution. Build from
source on the target machine for the other supported local hosts. The starter
keeps your application on the JVM and is not the native drop-in compiler.

## Dry-run without credentials

Use a clean checkout, Cargo 1.100.1 or newer (workspace publishing), JDK 26
(set `JAVA_HOME` to that JDK), Gradle 9.9.1, and `actionlint`. The
`Release packages` workflow may also be run manually without tags or secrets:
that path only builds and stages packages.

```sh
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=0
cargo publish --workspace --dry-run

actionlint .github/workflows/release.yml
```

Cargo knows the dependency order and uses a temporary registry overlay when the
packages are selected in one invocation. Running single-package dry-runs in that
order diagnoses individual failures, but does not put the verified dependencies
on crates.io. Do not use `--no-verify` to bypass a failing package build. Treat an
occupied crate name or immutable version as a release blocker even if the dry-run
only warns. On a version bump, update the workspace version and the version
requirements on its publishable path dependencies together. Checkout-only dev
paths intentionally have no version when their test graph cannot be published
(for example, tests of a proc macro that use the runtime that reexports it).

The CLI archive contains the shipped mapping registry. A packaged CLI uses
versioned runtime crates (including the eight Java adapter hosts); a CLI built
from a checkout uses workspace paths. No release-mode environment variable is
required when installing from crates.io. The release workflow compares the
mapping TOMLs inside the archive to `mappings/` and checks that every mapped
runtime package is included in the release workspace.

Before publishing, build and exercise the CLI from the verified `.crate`
archives instead of the checkout. The helper requires Python 3.12 or newer.
Its Cargo patch configuration resolves first-release versions to extracted
archives, while third-party crates still resolve through crates.io. The Maven
plugin and differential harness are run from the checkout, but use that CLI
binary and that Cargo configuration for the native build:

```sh
proof=$(mktemp -d)
python3 crates/ultrafast-cli/tests/prepare_packaged_cli.py \
  --packages target/package/tmp-registry --out "$proof/cli" --target-dir target
CARGO="$proof/cli/cargo-from-packages" ULTRAFAST="$proof/cli/ultrafast" \
  difftest/petclinic/run.sh --dropin
```

Require all 92 PetClinic comparisons to match. Also run
`difftest/realworld/run.sh --dropin` with the checkout CLI (no package wrapper)
and require all 31 Newman cases and 78 extra cases to match. See the
[PetClinic](../difftest/petclinic/) and [RealWorld](../difftest/realworld/)
harness directories for prerequisites. The archive proof is not an upload;
after publication, repeat the consumer smoke tests against the actual registry.

For signed Maven packaging, use a temporary file repository and an isolated
throwaway GPG key. If checking artifact assembly only, omit the key generation
and add `-Dgpg.skip=true` to the deploy commands.

```sh
stage=$(mktemp -d)
(
  set -eu
  export GNUPGHOME="$stage/gnupg"
  mkdir -m 700 "$GNUPGHOME"
  trap 'gpgconf --kill all' EXIT
  gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
    'Ultrafast release dry run <dry-run@example.invalid>' ed25519 sign 1d
  for pom in plugins/maven/pom.xml jvm/starter/pom.xml; do
    jvm/starter/mvnw -B -f "$pom" -Prelease deploy \
      "-DaltDeploymentRepository=dry-run::file://$stage/maven"
  done
)
```

The file repository must contain a main JAR, POM, sources and Javadoc for each
coordinate, and a valid `.asc` next to each signed file. To check the Central
uploader's staging without contacting Central, run the same POMs with
`-Prelease,central -Dgpg.skip=true -DskipUpload=true deploy`; a release version
produces a bundle, and a snapshot only stages artifacts. Neither path validates
publisher credentials or performs remote Central validation.

```sh
gradle -p plugins/gradle --no-daemon -Dmaven.repo.local="$stage/gradle" \
  validatePlugins publishToMavenLocal
gradle -p plugins/gradle --no-daemon publishPlugins --dry-run
```

Check the local Gradle implementation JAR, sources, Javadoc and marker POM. The
second command checks the Portal task graph without invoking the upload task;
it does not prove Portal approval. Inspect the staging output, then delete the
temporary directory (including the throwaway key).

### Current release blockers

- `ultrafast` on crates.io is an unrelated project; `ultrafast@0.0.1` is already
  taken. Choose an available package name or obtain ownership and a fresh version
  before publishing the facade. Do not point installers at that other crate.
- The first workspace upload exceeds the default [crates.io publishing limits](https://crates.io/docs/rate-limits),
  which allow a burst of five new crates and one additional new crate every ten
  minutes. Before using the single tag workflow, the owner must coordinate an
  increased limit with crates.io. A verifying dry-run does not exercise the
  server's upload limits.
- Pick a non-snapshot starter version and verify its final signed release bundle
  on the target Linux runner. Local macOS staging is not that gate.

## Credentials and tag

The repository owner must verify the `io.github.rlaope` Central namespace,
register the Plugin Portal publisher, check crates.io ownership/name availability
and publication limits, and add the following repository Actions secrets. Never
commit keys, tokens, or a populated Maven settings file.

| Secret | Value |
| --- | --- |
| `CARGO_REGISTRY_TOKEN` | crates.io publishing token for the release packages |
| `MAVEN_CENTRAL_USERNAME` | Sonatype Central Portal token username |
| `MAVEN_CENTRAL_PASSWORD` | Sonatype Central Portal token password |
| `GPG_PRIVATE_KEY` | ASCII-armored private signing key; make its public key discoverable to Central |
| `GPG_PASSPHRASE` | Passphrase for that signing key |
| `GRADLE_PUBLISH_KEY` | Gradle Plugin Portal API key |
| `GRADLE_PUBLISH_SECRET` | Gradle Plugin Portal API secret |

Only once the blockers, dry-runs, and exact-commit CI are cleared, push a new
annotated `vMAJOR.MINOR.PATCH` tag for that commit. The tag version must equal
both the Rust workspace version and the Maven plugin version (the Maven plugin
installs a matching CLI). The starter and Gradle plugin use their own checked-in
release versions. The [tag workflow](../.github/workflows/release.yml) refuses to
upload if a secret is missing or a gate fails. Keep tag creation restricted to
maintainers.

After a successful run, read back the exact versions in all three registries.
The initial Gradle publication can still be awaiting manual approval. Verify a
fresh Maven and Gradle consumer with the registry-installed CLI, and verify the
starter on Linux x86-64. Only then replace checkout-only installation status with
published versions in the README.

## If publishing stops partway

Registry writes are not atomic. Stop announcing the release, audit the exact
names and versions already visible in each registry, and resume only the missing
artifacts after fixing the cause and repeating dry-runs. Never move the tag or
retry all uploads blindly. A bad crates.io version can be yanked by its owner
with `cargo yank --registry crates-io --vers <version> <package>`; that prevents
new resolutions, not downloads by already locked consumers. Maven Central versions
are immutable and the Portal has its own removal policy. Publish a new corrected
version and tell users which version to avoid.
