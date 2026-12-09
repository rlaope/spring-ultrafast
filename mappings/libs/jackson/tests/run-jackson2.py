#!/usr/bin/env python3
"""Compare the Jackson 2 tree API with real Jackson Databind 2.20.0."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from testing import Differential, arguments, scratch

JARS = [
    ("com/fasterxml/jackson/core/jackson-databind/2.20.0/jackson-databind-2.20.0.jar", "a70e146a6bf2cba4f9cd367169787f50adcfbb57122bc2e9c8390cd0b397ac30"),
    ("com/fasterxml/jackson/core/jackson-core/2.20.0/jackson-core-2.20.0.jar", "bc0cf46075877201f8406ee7de2741ae7df6c066f5f0457bd80632a718c06e72"),
    ("com/fasterxml/jackson/core/jackson-annotations/2.20/jackson-annotations-2.20.jar", "959a2ffb2d591436f51f183c6a521fc89347912f711bf0cae008cdf045d95319"),
]


def main():
    args = arguments(__doc__)
    with scratch("jackson2") as directory:
        run = Differential(args, Path(directory), JARS, [HERE / "Jackson2TreeProbe.java"])
        run.compare("Jackson Databind 2.20.0", "Jackson2TreeProbe")


if __name__ == "__main__":
    main()
