#!/usr/bin/env python3
"""Compare Spring Security 7.2.0 heap adapters on JVM and native."""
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
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--probe", choices=("SecurityHostProbe", "PasswordHostProbe", "AuthenticationHostProbe"),
                        default="SecurityHostProbe")
    args = parser.parse_args()
    dep = args.maven_repository / "org/springframework"
    modules = ("crypto",) if args.probe == "PasswordHostProbe" else ("core", "config")
    jars = [dep / "security" / f"spring-security-{name}/7.2.0/spring-security-{name}-7.2.0.jar"
            for name in modules]
    jars.append(dep / "spring-core/7.0.11/spring-core-7.0.11.jar")
    if args.probe == "PasswordHostProbe":
        jars.append(args.maven_repository / "commons-logging/commons-logging/1.3.6/commons-logging-1.3.6.jar")
    cp_text = os.pathsep.join(str(jar.resolve(strict=True)) for jar in jars)
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen/security-host"),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    with tempfile.TemporaryDirectory(prefix="security-host-golden-") as temp:
        work = Path(temp)
        app = work / "app"
        sources = app / "src/main/java"
        sources.mkdir(parents=True)
        source = sources / f"{args.probe}.java"
        shutil.copyfile(Path(__file__).with_name(source.name), source)
        cp = work / "classpath.txt"
        cp.write_text(cp_text, encoding="utf-8")
        classes = work / "classes"
        subprocess.run([java("javac"), "--release", "17", "-cp", cp_text, "-d", classes, source], check=True)
        argv = ["+customized"]
        expected = subprocess.check_output([java("java"), "-cp", os.pathsep.join((str(classes), cp_text)), source.stem, *argv])
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", cp]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            missing = {
                "SecurityHostProbe": "org.springframework.security.core.authority.SimpleGrantedAuthority",
                "PasswordHostProbe": "org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder",
                "AuthenticationHostProbe": "org.springframework.security.core.context.SecurityContextHolder",
            }[args.probe]
            if red.returncode != 1 or f"UF0001 unsupported {missing}".encode() not in red.stderr:
                raise SystemExit(f"missing regression witness: {red.returncode}: {red.stderr!r}")
            print(f"RED: JVM runs {args.probe}; native {missing} is UF0001")
            return
        native = subprocess.run([*command, "--out", work / "generated"], env=env, capture_output=True, text=True)
        if native.returncode:
            raise SystemExit(native.stderr)
        actual = subprocess.check_output([native.stdout.strip(), *argv])
        if not expected or actual != expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        print(f"Spring Security: {len(actual.splitlines())} identical output lines")


if __name__ == "__main__":
    main()
