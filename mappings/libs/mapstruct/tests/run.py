#!/usr/bin/env python3
"""Compare the output of the real MapStruct processor on the JVM and native heap."""
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from testing import Differential, arguments, scratch

JARS = [
    ("org/mapstruct/mapstruct/1.6.3/mapstruct-1.6.3.jar", "00b52467f31d482f8673b0b74306f4be0a305cdce31e587bc1b3d7bf779f1dbf"),
    ("org/mapstruct/mapstruct-processor/1.6.3/mapstruct-processor-1.6.3.jar", "0305b6e2eee678974cde0c4e87e09d66926290b640173ec3ca5a81dedbc56bff"),
]


def rejected(run, expected):
    result = subprocess.run(run.build + ["--check-only"], capture_output=True, text=True, env=run.env)
    if result.returncode == 0 or expected not in result.stderr or "github.com/rlaope/spring-ultrafast/issues/new" not in result.stderr:
        raise SystemExit(f"expected {expected!r}, got {result.stderr}")
    print(f"Rejected: {expected}")


def main():
    args = arguments(__doc__)
    with scratch("mapstruct") as directory:
        work = Path(directory)
        run = Differential(args, work, JARS, [HERE / "MapStructProbe.java"])
        run.compare("MapStruct 1.6.3", "MapStructProbe", "org.mapstruct.ap.MappingProcessor")
        source = run.source / "MapStructProbe.java"
        original = source.read_text(encoding="utf-8")
        source.write_text(original.replace('componentModel = "default"', 'componentModel = "spring"'), encoding="utf-8")
        rejected(run, 'UF0101 unsupported MapStruct without explicit componentModel="default" at MapStructProbe.java:9')
        expression = "PersonMapper mapper = Mappers.getMapper(PersonMapper.class);"
        line = original[:original.index(expression)].count("\n") + 1
        source.write_text(original.replace(expression, "Class<PersonMapper> token = PersonMapper.class; PersonMapper mapper = Mappers.getMapper(token);"), encoding="utf-8")
        rejected(run, f"UF0101 unsupported MapStruct factory without a direct @Mapper class literal at MapStructProbe.java:{line}")
        source.write_text(original, encoding="utf-8")
        (work / "classpath").write_text(os.pathsep.join(run.jars[:1]), encoding="utf-8")
        rejected(run, "UF0101 unsupported MapStruct requires its annotation processor on the supplied classpath at MapStructProbe.java:9")


if __name__ == "__main__":
    main()
