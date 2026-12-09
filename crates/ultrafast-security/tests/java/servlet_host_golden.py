#!/usr/bin/env python3
"""Compare the servlet filter bridge with Spring Web and Jakarta Servlet on the JVM."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    fixture = Path(__file__).resolve().parent
    repo = fixture.parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=repo / "target/debug/ultrafast")
    parser.add_argument("--maven-repository", type=Path, default=Path.home() / ".m2/repository")
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--dsl", action="store_true")
    args = parser.parse_args()
    coordinates = [
        *(("org/springframework", f"spring-{part}", "7.0.11") for part in ("core", "beans", "context", "web", "test")),
        ("jakarta/servlet", "jakarta.servlet-api", "6.1.0"),
        ("commons-logging", "commons-logging", "1.3.6"),
    ]
    if args.dsl:
        coordinates += [
            *(("org/springframework", f"spring-{part}", "7.0.11") for part in ("aop", "expression", "webmvc")),
            *(("org/springframework/security", f"spring-security-{part}", "7.2.0") for part in ("config", "core", "crypto", "web")),
            *(("io/micrometer", f"micrometer-{part}", "1.18.0") for part in ("commons", "observation")),
            ("jakarta/annotation", "jakarta.annotation-api", "3.0.0"),
            ("org/jspecify", "jspecify", "1.0.0"),
        ]
    probe = "Dsl" if args.dsl else "Servlet"
    driver = "dsl" if args.dsl else "servlet"
    missing = (b"org.springframework.security.config.annotation.web.builders.HttpSecurity" if args.dsl
               else b"jakarta.servlet.FilterChain")
    cp_text = os.pathsep.join(str((args.maven_repository / g / a / v / f'{a}-{v}.jar').resolve(strict=True))
                             for g, a, v in coordinates)
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen/security-host"),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    with tempfile.TemporaryDirectory(prefix="servlet-host-golden-") as temp:
        work = Path(temp)
        app = work / "app"
        sources = app / "src/main/java"
        sources.mkdir(parents=True)
        source = sources / f"{probe}HostProbe.java"
        shutil.copyfile(fixture / source.name, source)
        cp = work / "classpath.txt"
        cp.write_text(cp_text, encoding="utf-8")
        classes = work / "classes"
        oracle = f"{probe}Oracle"
        subprocess.run([java("javac"), "--release", "17", "-cp", cp_text, "-d", classes, source,
                        fixture / f"{oracle}.java"], check=True)
        expected = subprocess.check_output([java("java"), "-cp", os.pathsep.join((str(classes), cp_text)), oracle])
        generated = work / "generated"
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", cp]
        if args.baseline:
            result = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            if result.returncode != 1 or b"UF0001 unsupported " + missing not in result.stderr:
                raise SystemExit(f"missing regression witness: {result.returncode}: {result.stderr!r}")
            print(f"RED: JVM runs {probe}; native {missing.decode()} is UF0001")
            return
        if args.dsl:
            command += ["--mappings", fixture / "dsl-mappings", "--adapter-crate",
                        f"ultrafast-security-host={repo / 'crates/ultrafast-security/java-adapters'}"]
        subprocess.run([*command, "--out", generated], env=env, check=True, stdout=subprocess.DEVNULL)
        shutil.copyfile(fixture / f"{driver}-driver.rs", generated / "src/main.rs")
        actual = subprocess.check_output(["cargo", "run", "--quiet"], cwd=generated, env=env)
        if not expected or actual != expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        section = "HttpSecurity policy" if args.dsl else "Servlet filter callbacks"
        print(f"{section}: {len(actual.splitlines())} identical output lines")
        if args.dsl:
            source.write_text(source.read_text(encoding="utf-8").replace("SessionCreationPolicy.STATELESS",
                                                                       "SessionCreationPolicy.IF_REQUIRED"),
                              encoding="utf-8")
            rejected = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            if rejected.returncode != 1 or not all(part in rejected.stderr for part in (
                b"UF0001 unsupported org.springframework.security.config.http.SessionCreationPolicy#IF_REQUIRED",
                b"DslHostProbe.java:", b"issues/new?template=unsupported-api.yml",
            )):
                raise SystemExit(f"unsupported session policy not rejected: {rejected.stderr!r}")
            print("Unsupported session policy rejected at its Java source location")


if __name__ == "__main__":
    main()
