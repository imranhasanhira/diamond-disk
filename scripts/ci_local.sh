#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

RUN_MACOS=1
RUN_SWIFT=1
RUN_LINUX=1

for arg in "$@"; do
  case "$arg" in
    --skip-linux) RUN_LINUX=0 ;;
    --skip-swift) RUN_SWIFT=0 ;;
    --macos-only) RUN_LINUX=0 ;;
    --linux-only) RUN_MACOS=0; RUN_SWIFT=0 ;;
    -h|--help)
      echo "Usage: $0 [--skip-linux] [--skip-swift] [--macos-only] [--linux-only]"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

pass() { printf "PASS: %s\n" "$1"; }

if [[ "$RUN_MACOS" -eq 1 ]]; then
  echo "==> macOS: cbindgen header drift"
  cbindgen --quiet --config scanner-core/cbindgen.toml scanner-core --output /tmp/scanner_core.h
  diff -u mac-app/Sources/CScannerCore/scanner_core.h /tmp/scanner_core.h
  rm -f /tmp/scanner_core.h
  pass "macOS header drift"

  echo "==> macOS: scanner-core clippy"
  cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings
  pass "macOS scanner-core clippy"

  echo "==> macOS: scanner-core tests"
  cargo test --manifest-path scanner-core/Cargo.toml
  pass "macOS scanner-core tests"
fi

if [[ "$RUN_SWIFT" -eq 1 ]]; then
  echo "==> macOS: swift tests"
  cargo build --manifest-path scanner-core/Cargo.toml --lib
  mkdir -p scanner-core/target/current
  cp scanner-core/target/debug/libscanner_core.a scanner-core/target/current/libscanner_core.a
  swift test --package-path mac-app
  pass "macOS swift tests"
fi

if [[ "$RUN_LINUX" -eq 1 ]]; then
  LINUX_IMAGE="${LINUX_IMAGE:-rust:1.100-bookworm}"
  echo "==> Linux (Docker --rm, image=$LINUX_IMAGE): scanner-core tests & clippy"
  docker run --rm \
    -v "$ROOT:/work" \
    -w /work \
    -e CARGO_TARGET_DIR=/tmp/dd-linux-target \
    "$LINUX_IMAGE" \
    sh -c 'set -e; rustup component add clippy >/dev/null; cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings; cargo test --manifest-path scanner-core/Cargo.toml'
  pass "Linux scanner-core tests & clippy"
fi

echo "==> All selected local CI checks passed."
