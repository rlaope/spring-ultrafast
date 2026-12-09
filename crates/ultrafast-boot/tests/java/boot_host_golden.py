#!/usr/bin/env python3
"""Run the same Boot application against Boot 4.2.0 and the generated host."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    repo = Path(__file__).resolve().parents[4]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=repo / "target/debug/ultrafast")
    parser.add_argument("--maven-repository", type=Path, default=Path.home() / ".m2/repository")
    args = parser.parse_args()

    def jar(group, artifact, version):
        return (args.maven_repository / group / artifact / version /
                f"{artifact}-{version}.jar").resolve(strict=True)

    framework = "org/springframework"
    dependencies = [jar(framework, "spring-" + name, "7.0.11")
                    for name in ("aop", "beans", "context", "core", "expression")]
    dependencies.extend(jar(framework + "/boot", name, "4.2.0")
                        for name in ("spring-boot", "spring-boot-autoconfigure"))
    dependencies.append(jar("commons-logging", "commons-logging", "1.3.5"))
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen/boot-host"),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    with tempfile.TemporaryDirectory(prefix="boot-host-golden-") as temp:
        work = Path(temp)
        project = work / "app"
        sources = project / "src/main/java/bootgolden"
        sources.mkdir(parents=True)
        source = sources / "BootHostProbe.java"
        shutil.copyfile(Path(__file__).with_name(source.name), source)
        resources = project / "src/main/resources"
        resources.mkdir()
        config = resources / "application.properties"
        config.write_text("spring.main.banner-mode=off\nspring.main.log-startup-info=false\nprobe.prefix=Property:\nprobe.label=Bound\n",
                          encoding="utf-8")
        cp = work / "classpath.txt"
        cp.write_text(os.pathsep.join(map(str, dependencies)), encoding="utf-8")
        classes = work / "classes"
        subprocess.run([java("javac"), "--release", "17", "-cp", cp.read_text(),
                        "-d", classes, source], check=True)
        argv = ["--spring.main.banner-mode=off"]
        expected = subprocess.check_output([java("java"), "-cp",
                                            os.pathsep.join(map(str, (classes, resources, *dependencies))),
                                            "bootgolden.BootHostProbe", *argv], cwd=work)
        if expected != b"before=0\nconstructed=2\nnonNull=true\ndistinct=true\nbean=Property:Bound\ncomponent-count=2\nsingleton=true\ncontextIdentity=true\n":
            raise SystemExit(f"unexpected JVM result: {expected!r}")
        command = [args.cli.resolve(), "build", "--java", project, "--classpath", cp,
                   "--out", work / "generated"]
        result = subprocess.run(command, env=env, capture_output=True, text=True)
        if result.returncode:
            raise SystemExit(result.stderr)
        actual = subprocess.check_output([result.stdout.strip(), *argv], cwd=work)
        if actual != expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        print(actual.decode(), end="")
        config.write_text("spring.main.log-startup-info=false\nspring.main.banner-mode=invalid\n",
                          encoding="utf-8")
        # Translation requires a fresh output directory for each build.
        command[command.index("--out") + 1] = work / "invalid-generated"
        failure = subprocess.run(command, env=env, capture_output=True, text=True)
        if failure.returncode == 0 or not all(token in failure.stderr for token in (
                "UF0100 unsupported", "src/main/resources/application.properties:2",
                "issues/new?template=unsupported-api.yml")):
            raise SystemExit(f"expected origin-aware Boot preflight error: {failure.stderr}")
        print("Unsupported banner configuration rejected by native build preflight")
        config.write_text("spring.main.banner-mode=off\nspring.main.log-startup-info=false\nprobe.prefix=Property:\nprobe.label=Bound\n",
                          encoding="utf-8")
        original = source.read_text(encoding="utf-8")
        second_line = next(i for i, line in enumerate(original.splitlines(), 1)
                           if "second = SpringApplication.run" in line)
        location = f"bootgolden/BootHostProbe.java:{second_line}"
        for label, argument, diagnostic in (
                ("dynamic", "first.getClass()", "requires a direct call with a primary class literal"),
                ("wrong", "String.class", "expected a translated @SpringBootApplication")):
            source.write_text(original.replace(
                "second = SpringApplication.run(BootHostProbe.class, args)",
                f"second = SpringApplication.run({argument}, args)"), encoding="utf-8")
            command[command.index("--out") + 1] = work / f"{label}-primary"
            failure = subprocess.run(command, env=env, capture_output=True, text=True)
            if failure.returncode == 0 or not all(token in failure.stderr for token in (
                    "UF0001 unsupported", diagnostic, location, "issues/new?template=unsupported-api.yml")):
                raise SystemExit(f"expected {label} primary rejection: {failure.stderr}")
            if label == "dynamic" and (work / f"{label}-primary").exists():
                raise SystemExit("dynamic primary emitted a workspace")
            print(f"{label} primary rejected at {location}")
        for label, replacement, expected in (
                ("duplicate", '@Component("probeService")', "duplicate translated bean probeService"),
                ("proxy", '@Configuration(proxyBeanMethods = true)',
                 "@Bean requires @Configuration(proxyBeanMethods = false)")):
            needle = "@Component" if label == "duplicate" else "@Configuration(proxyBeanMethods = false)"
            source.write_text(original.replace(needle, replacement), encoding="utf-8")
            command[command.index("--out") + 1] = work / f"{label}-beans"
            failure = subprocess.run(command, env=env, capture_output=True, text=True)
            if failure.returncode == 0 or not all(token in failure.stderr for token in (
                    "UF0100 unsupported", expected, "bootgolden/BootHostProbe.java:",
                    "issues/new?template=unsupported-api.yml")):
                raise SystemExit(f"expected {label} bean rejection: {failure.stderr}")
            print(f"{label} bean definition rejected in static preflight")


if __name__ == "__main__":
    main()
