#!/usr/bin/env python3
"""Compare mapped collection helpers against Apache Commons Collections 4.6.0."""
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from testing import Differential, arguments, scratch

JAR = (
    "org/apache/commons/commons-collections4/4.6.0/commons-collections4-4.6.0.jar",
    "4e0d0896bac5356cead277bac0283f09813e14417e3e84e0c86b573b54d218a3",
)


def main():
    args = arguments(__doc__)
    with scratch("commons-collections4") as directory:
        run = Differential(args, Path(directory), [JAR], [HERE / "CollectionsProbe.java"])
        run.compare("Commons Collections 4.6.0", "CollectionsProbe")
        source = run.source / "CollectionsProbe.java"
        original = source.read_text(encoding="utf-8")
        expression = "destination.size()"
        line = original[:original.index(expression)].count("\n") + 1
        source.write_text(original.replace(expression, "CollectionUtils.isEmpty(destination)"), encoding="utf-8")
        result = subprocess.run(run.build + ["--check-only"], capture_output=True, text=True, env=run.env)
        expected = ("UF0001 unsupported org.apache.commons.collections4.CollectionUtils#isEmpty"
                    f"(java.util.Collection) at CollectionsProbe.java:{line}")
        if result.returncode == 0 or expected not in result.stderr or "github.com/rlaope/spring-ultrafast/issues/new" not in result.stderr:
            raise SystemExit(f"expected {expected!r}, got {result.stderr}")
        print(f"Rejected: {expected}")


if __name__ == "__main__":
    main()
