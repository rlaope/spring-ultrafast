#!/usr/bin/env python3
"""Compare translated build-time hints with Spring's bean-factory AOT processor."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]


def manifest_lines(manifest):
    lines = ["resources\t" + ",".join(sorted(group)) for group in manifest["resources"]]
    for item in manifest["reflection"]:
        lines.append(f"type\t{item['type']}\t{str(item['serialization']).lower()}")
        for method in item["methods"]:
            lines.append(f"method\t{item['type']}\t{method['name']}\t{','.join(method['parameters'])}\t{method['mode']}")
    return sorted(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=REPO / "target/debug/ultrafast")
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    m2 = Path.home() / ".m2/repository"
    def jar(group, artifact, version):
        return (m2 / group / artifact / version / f"{artifact}-{version}.jar").resolve(strict=True)
    deps = [jar("org/springframework", f"spring-{name}", "7.0.11")
            for name in ("aop", "beans", "context", "core", "expression")]
    deps += [jar("org/springframework/boot", name, "4.2.0")
             for name in ("spring-boot", "spring-boot-autoconfigure")]
    deps += [jar("commons-logging", "commons-logging", "1.3.5"),
             jar("org/thymeleaf", "thymeleaf", "3.1.7.RELEASE")]
    java_home = os.environ.get("JAVA_HOME")
    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    env.setdefault("CARGO_TARGET_DIR", str(REPO / "target/ultrafast-gen/boot-host"))
    with tempfile.TemporaryDirectory(prefix="boot-aot-golden-") as temp:
        work = Path(temp)
        app = work / "app"
        source = app / "src/main/java/bootgolden/AotBootProbe.java"
        source.parent.mkdir(parents=True)
        shutil.copyfile(HERE / source.name, source)
        resources = app / "src/main/resources"
        (resources / "probe").mkdir(parents=True)
        (resources / "probe/index.html").write_text("<!doctype html>\n", encoding="utf-8")
        (resources / "application.properties").write_text(
            "spring.main.banner-mode=off\nspring.main.log-startup-info=false\n", encoding="utf-8")
        cp = work / "classpath.txt"
        cp.write_text(os.pathsep.join(map(str, deps)), encoding="utf-8")
        classes = work / "classes"
        subprocess.run([java("javac"), "--release", "17", "-cp", cp.read_text(),
                        "-d", classes, source, HERE / "AotOracle.java"], check=True)
        runtime_cp = os.pathsep.join(map(str, (classes, resources, *deps)))
        expected = sorted(subprocess.check_output([java("java"), "-cp", runtime_cp,
                          "org.springframework.context.aot.AotOracle"], text=True).splitlines())
        if not any(line.startswith("resources\t") for line in expected) or not any(line.startswith("method\t") for line in expected):
            raise SystemExit(f"JVM did not execute the registrar: {expected!r}")
        generated = work / "generated"
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", cp, "--out"]
        result = subprocess.run([*command, generated], env=env, capture_output=True, text=True)
        if args.baseline:
            if result.returncode == 0 or "UF0001 unsupported org.springframework.context.annotation.ImportRuntimeHints" not in result.stderr:
                raise SystemExit(f"expected unlinked AOT path: {result.stderr}")
            print("RED: JVM AOT executed the registrar; native @ImportRuntimeHints is unlinked")
            return
        if result.returncode:
            raise SystemExit(result.stderr)
        manifest = json.loads((generated / "aot/runtime-hints.json").read_text())
        actual = manifest_lines(manifest)
        if actual != expected or len(manifest["registrars"]) != 1:
            raise SystemExit(f"AOT hints differ: JVM {expected!r}; native {actual!r}")
        jvm = subprocess.check_output([java("java"), "-cp", runtime_cp, "bootgolden.AotBootProbe"])
        native = subprocess.check_output([result.stdout.strip()])
        if jvm != b"main\n" or native != jvm:
            raise SystemExit(f"stdout differs: JVM {jvm!r}; native {native!r}")
        print(f"{len(actual)} JVM/native AOT entries identical, deduplicated registrar; runtime main identical")
        original = source.read_text(encoding="utf-8")
        source.write_text(original.replace('registerPattern("probe/index.html")',
                                           'registerPattern("/invalid")'), encoding="utf-8")
        bad = work / "invalid"
        failed = subprocess.run([*command, bad], env=env, capture_output=True, text=True)
        if failed.returncode == 0 or not all(text in failed.stderr for text in (
                "Application AOT failed", "UF0001", "bootgolden/AotBootProbe.java:",
                "must not start with", "issues/new?template=unsupported-api.yml")):
            raise SystemExit(f"expected a located registrar failure: {failed.stderr}")
        if (bad / "aot/runtime-hints.json").exists():
            raise SystemExit("failing registrar left a hint manifest")
        print("Throwing registrar rejected before the final native build")


if __name__ == "__main__":
    main()
