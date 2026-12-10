#!/usr/bin/env bash
# Exercise a prebuilt, unchanged Maven drop-in binary against a fresh local PostgreSQL database.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
exec python3 "$here/soak.py" "$@"
