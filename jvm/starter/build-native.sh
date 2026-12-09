#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
case "$(uname -s)" in
  Darwin) library=libultrafast_starter.dylib ;;
  Linux)  library=libultrafast_starter.so ;;
  *) printf >&2 'Ultrafast starter: unsupported native build host %s\n' "$(uname -s)"; exit 1 ;;
esac
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
cargo build --locked --release --manifest-path native/Cargo.toml --target-dir native/target
mkdir -p "$1/META-INF/ultrafast"
install -m 0644 "native/target/release/$library" "$1/META-INF/ultrafast/$library"
