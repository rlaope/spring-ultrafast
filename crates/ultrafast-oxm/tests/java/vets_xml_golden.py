#!/usr/bin/env python3
"""Compare the translated live-heap JAXB writer with Spring's XML converter."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[4]
PKG = Path("org/springframework/samples/petclinic")
M2 = Path.home() / ".m2/repository"
SPRING = "7.0.11"
DEPS = [
    *(f"org/springframework/spring-{artifact}/{SPRING}/spring-{artifact}-{SPRING}.jar"
      for artifact in ("beans", "core", "test", "web")),
    "commons-logging/commons-logging/1.3.6/commons-logging-1.3.6.jar",
    "jakarta/xml/bind/jakarta.xml.bind-api/4.0.5/jakarta.xml.bind-api-4.0.5.jar",
    "jakarta/persistence/jakarta.persistence-api/3.2.0/jakarta.persistence-api-3.2.0.jar",
    "jakarta/validation/jakarta.validation-api/3.1.1/jakarta.validation-api-3.1.1.jar",
    "jakarta/activation/jakarta.activation-api/2.1.4/jakarta.activation-api-2.1.4.jar",
    "org/eclipse/angus/angus-activation/2.0.3/angus-activation-2.0.3.jar",
    "com/sun/istack/istack-commons-runtime/4.1.2/istack-commons-runtime-4.1.2.jar",
    *(f"org/glassfish/jaxb/{artifact}/4.0.9/{artifact}-4.0.9.jar"
      for artifact in ("jaxb-runtime", "jaxb-core", "txw2")),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/ultrafast")
    parser.add_argument("--petclinic", type=Path, required=True)
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    java_bin = Path(os.environ["JAVA_HOME"]) / "bin"
    fixtures = Path(__file__).resolve().parent
    dependencies = [str((M2 / jar).resolve(strict=True)) for jar in DEPS]
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0",
               CARGO_TARGET_DIR=str(ROOT / "target/ultrafast-gen"))
    with tempfile.TemporaryDirectory(prefix="pc3c-jaxb-") as tmp:
        work = Path(tmp)
        app = work / "app"
        package = app / "src/main/java" / PKG
        for source in ("model/BaseEntity", "model/NamedEntity", "model/Person",
                       "vet/Vets", "vet/Vet", "vet/Specialty"):
            dst = package / f"{source}.java"
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(args.petclinic / "src/main/java" / PKG / f"{source}.java", dst)
        probe = fixtures / "VetsXmlProbe.java"
        shutil.copyfile(probe, package / "vet" / probe.name)
        oracle = work / "oracle"
        subprocess.run([java_bin / "javac", "--release", "17", "-cp", os.pathsep.join(dependencies),
                        "-d", oracle, fixtures / "XmlOracle.java"], check=True)
        cp = os.pathsep.join([str(oracle), *dependencies])
        cls = work / "classes"
        subprocess.run([java_bin / "javac", "--release", "17", "-cp", cp, "-d", cls,
                        *sorted(package.rglob("*.java"))], check=True)
        expected = subprocess.check_output([java_bin / "java", "-cp", os.pathsep.join((str(cls), cp)),
                                            "org.springframework.samples.petclinic.vet.VetsXmlProbe"])
        print(expected.decode(), end="", flush=True)
        if not args.baseline:
            fixture = work / "fixture"
            fixture_package = fixture / "src/main/java" / PKG / "vet"
            fixture_package.mkdir(parents=True)
            shutil.copyfile(probe, fixture_package / probe.name)
            shutil.copyfile(fixtures / "XmlTypes.java", fixture_package / "XmlTypes.java")
            fixture_classes = work / "fixture-classes"
            subprocess.run([java_bin / "javac", "--release", "17", "-cp", cp, "-d", fixture_classes,
                            *sorted(fixture_package.glob("*.java"))], check=True)
            fixture_expected = subprocess.check_output([java_bin / "java", "-cp", os.pathsep.join((str(fixture_classes), cp)),
                                                        "org.springframework.samples.petclinic.vet.VetsXmlProbe"])
            if expected != fixture_expected:
                raise SystemExit(f"Fixture JAXB differs from unchanged PetClinic: {fixture_expected!r}")
            app = fixture
        classpath = work / "classpath.txt"
        classpath.write_text(cp, encoding="utf-8")
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", classpath]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            for name in (b"XmlElement", b"XmlRootElement"):
                if red.returncode != 1 or b"UF0001 unsupported jakarta.xml.bind.annotation." + name not in red.stderr:
                    raise SystemExit(f"missing regression witness: {red.returncode}: {red.stderr!r}")
            print("RED: real XML converter wrote both bodies; JAXB annotations are unlinked")
            return
        native = subprocess.run([*command, "--mappings", fixtures / "xml-oracle-mappings",
                                 "--out", work / "generated"], env=env, capture_output=True, text=True)
        if native.returncode:
            raise SystemExit(native.stderr)
        actual = subprocess.check_output([native.stdout.strip()])
        if not expected or actual != expected:
            raise SystemExit(f"XML bytes differ: JVM {expected!r}; native {actual!r}")
        print(f"Spring JAXB converter: {len(actual.splitlines())} byte-identical bodies")


if __name__ == "__main__":
    main()
