#!/usr/bin/env python3
"""Compare the default manual cache with real Caffeine 3.2.3."""
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from testing import Differential, arguments, scratch

JAR = (
    "com/github/ben-manes/caffeine/caffeine/3.2.3/caffeine-3.2.3.jar",
    "ca70c90a5d1ce1511880ce9c93d4ad22108f61111d3daf91eb52762b571bd179",
)


def main():
    args = arguments(__doc__)
    with scratch("caffeine") as directory:
        run = Differential(args, Path(directory), [JAR], [HERE / "CaffeineProbe.java"])
        run.compare("Caffeine 3.2.3", "CaffeineProbe")
        source = run.source / "CaffeineProbe.java"
        text = source.read_text(encoding="utf-8")
        call = "Caffeine.newBuilder().build()"
        line = text[:text.index(call)].count("\n") + 1
        source.write_text(text.replace(call, "Caffeine.newBuilder().maximumSize(1).build()", 1), encoding="utf-8")
        result = subprocess.run(run.build + ["--check-only"], capture_output=True, text=True, env=run.env)
        expected = f"UF0001 unsupported com.github.benmanes.caffeine.cache.Caffeine#maximumSize(long) at CaffeineProbe.java:{line}"
        if result.returncode == 0 or expected not in result.stderr or "github.com/rlaope/spring-ultrafast/issues/new" not in result.stderr:
            raise SystemExit(f"expected {expected!r}, got {result.stderr}")
        print(f"Rejected: {expected}")


if __name__ == "__main__":
    main()
