#!/usr/bin/env python3
"""Compare translated Commons Lang calls with Apache Commons Lang 3.20.0."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from testing import Differential, arguments, scratch

JAR = (
    "org/apache/commons/commons-lang3/3.20.0/commons-lang3-3.20.0.jar",
    "69e5c9fa35da7a51a5fd2099dfe56a2d8d32cf233e2f6d770e796146440263f4",
)


def main():
    args = arguments(__doc__)
    with scratch("commons-lang3") as directory:
        run = Differential(args, Path(directory), [JAR], [HERE / "LangProbe.java"])
        run.compare("Commons Lang 3.20.0", "LangProbe")


if __name__ == "__main__":
    main()
