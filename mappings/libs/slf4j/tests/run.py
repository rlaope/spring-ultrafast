#!/usr/bin/env python3
"""Compare real SLF4J and Logback (including a Lombok logger) with the native heap."""
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from testing import Differential, arguments, scratch

JARS = [
    ("org/slf4j/slf4j-api/2.0.17/slf4j-api-2.0.17.jar", "7b751d952061954d5abfed7181c1f645d336091b679891591d63329c622eb832"),
    ("ch/qos/logback/logback-classic/1.5.18/logback-classic-1.5.18.jar", "3e1533d0321f8815eef46750aee0111b41554f9a4644c3c4d2d404744b09f60f"),
    ("ch/qos/logback/logback-core/1.5.18/logback-core-1.5.18.jar", "85139e7b57b464f8e5e36326dd81317648bed199ccc4f98cd42585f8d7571027"),
    ("org/projectlombok/lombok/1.18.48/lombok-1.18.48.jar", "85477a4655ebb2c074a9099cfb749be454449fee564d4282610df1b85f7c508b"),
]


OTHER_PROVIDER = (
    "org/slf4j/slf4j-simple/2.0.17/slf4j-simple-2.0.17.jar",
    "ddfea59ac074c6d3e24ac2c38622d2d963895e17f70b38ed4bdae4d780be6964",
)


def rejected(run, options, expected):
    result = subprocess.run(run.build + options, capture_output=True, text=True, env=run.env)
    if (result.returncode == 0 or expected not in result.stderr
            or "github.com/rlaope/spring-ultrafast/issues/new" not in result.stderr):
        raise SystemExit(f"expected {expected!r}, got {result.stderr}")
    print(f"Rejected: {expected}")


def main():
    args = arguments(__doc__)
    logback = HERE.parents[1] / "logback/tests"
    sources = [HERE / "LoggingProbe.java", logback / "LogbackProbe.java"]
    resources = [logback / "logback.xml"]
    with scratch("slf4j") as directory:
        work = Path(directory)
        run = Differential(args, work, JARS, sources, resources)
        run.compare("SLF4J 2.0.17 / Logback 1.5.18", "LoggingProbe",
                    "lombok.launch.AnnotationProcessorHider$AnnotationProcessor")
        xml = run.resources / "logback.xml"
        xml.write_text(xml.read_text().replace("%level", "%d{HH:mm:ss}"), encoding="utf-8")
        rejected(run, ["--out", work / "bad-pattern"],
                 "UF0100 unsupported Logback XML outside the single-console configuration at src/main/resources/logback.xml:1")
        source = run.source / "LoggingProbe.java"
        lines = source.read_text().splitlines(keepends=True)
        line = next(i for i, text in enumerate(lines) if "starting café" in text)
        lines[line] = '        log.info("starting {}", "café");\n'
        source.write_text("".join(lines), encoding="utf-8")
        rejected(run, ["--check-only"], f"UF0001 unsupported org.slf4j.Logger#info(java.lang.String,java.lang.Object) at LoggingProbe.java:{line + 1}")
    with scratch("slf4j-provider") as directory:
        work = Path(directory)
        run = Differential(args, work, JARS + [OTHER_PROVIDER], sources, resources)
        rejected(run, ["--out", work / "multiple-providers"], "UF0100 unsupported SLF4J provider other than Logback")


if __name__ == "__main__":
    main()
