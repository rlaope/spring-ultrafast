#!/usr/bin/env python3
"""Compare the translated Spring HTTP value API with the real Spring jars."""

import argparse
from pathlib import Path

from core_golden import REPO, compare


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("jars", nargs="+", type=Path)
    parser.add_argument("--cli", type=Path, default=REPO / "target/debug/ultrafast")
    args = parser.parse_args()
    compare(args.cli.resolve(), [jar.resolve(strict=True) for jar in args.jars], "SpringHttpProbe")


if __name__ == "__main__":
    main()
