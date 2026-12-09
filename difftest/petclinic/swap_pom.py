#!/usr/bin/env python3
"""Apply the pinned PetClinic plugin swap and verify it is the sole edit."""
import argparse
import subprocess
from pathlib import Path

OLD = (b"      <plugin>\n"
       b"        <groupId>org.springframework.boot</groupId>\n"
       b"        <artifactId>spring-boot-maven-plugin</artifactId>\n")
NEW = (b"      <plugin>\n"
       b"        <groupId>io.github.rlaope</groupId>\n"
       b"        <artifactId>ultrafast-maven-plugin</artifactId>\n")


def compare(reference: Path, native: Path, expected: int, *options: str) -> bytes:
    result = subprocess.run(["git", "diff", "--no-index", *options, "--", reference, native],
                            stdout=subprocess.PIPE, check=False)
    if result.returncode != expected:
        raise SystemExit(f"unexpected git diff --no-index status {result.returncode}:\n"
                         f"{result.stdout.decode(errors='replace')}")
    return result.stdout


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("native", type=Path)
    parser.add_argument("--verify", action="store_true", help="verify after Maven ran")
    args = parser.parse_args()
    original, replaced = args.reference / "pom.xml", args.native / "pom.xml"
    data = original.read_bytes()
    if data.count(OLD) != 1:
        raise SystemExit("expected exactly one active Spring Boot plugin declaration")
    swapped = data.replace(OLD, NEW, 1)
    if not args.verify:
        compare(args.reference, args.native, 0, "--exit-code")
        replaced.write_bytes(swapped)
    if replaced.read_bytes() != swapped:
        raise SystemExit("the native pom.xml differs by more than the exact plugin coordinates")
    compare(args.reference / "src", args.native / "src", 0, "--exit-code")
    if not args.verify:
        print(compare(original, replaced, 1, "--no-ext-diff").decode(), end="")


if __name__ == "__main__":
    main()
