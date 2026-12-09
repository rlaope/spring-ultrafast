#!/usr/bin/env python3
"""Compare the mapped Guava primitives with the real Guava 33.5.0-jre library."""
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from testing import Differential, arguments, scratch

JAR = (
    "com/google/guava/guava/33.5.0-jre/guava-33.5.0-jre.jar",
    "1e301f0c52ac248b0b14fdc3d12283c77252d4d6f48521d572e7d8c4c2cc4ac7",
)


def main():
    args = arguments(__doc__)
    with scratch("guava") as directory:
        run = Differential(args, Path(directory), [JAR], [HERE / "GuavaProbe.java"])
        run.compare("Guava 33.5.0-jre", "GuavaProbe")
        source = run.source / "GuavaProbe.java"
        original = source.read_text(encoding="utf-8")
        expression = 'Strings.commonPrefix("a😃", "a😄")'
        line = original[:original.index(expression)].count("\n") + 1
        source.write_text(original.replace(expression, 'Strings.commonPrefix((CharSequence) "a😃", "a😄")'), encoding="utf-8")
        result = subprocess.run(run.build + ["--check-only"], capture_output=True, text=True, env=run.env)
        expected = ("UF0001 unsupported com.google.common.base.Strings#commonPrefix"
                    "(java.lang.CharSequence,java.lang.CharSequence) (argument 0 requires attributed type java.lang.String)"
                    f" at GuavaProbe.java:{line}")
        if result.returncode == 0 or expected not in result.stderr or "github.com/rlaope/spring-ultrafast/issues/new" not in result.stderr:
            raise SystemExit(f"expected {expected!r}, got {result.stderr}")
        print(f"Rejected: {expected}")


if __name__ == "__main__":
    main()
