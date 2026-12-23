#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

RUN_MACOS=1
RUN_SWIFT=1
RUN_LINUX=1
RUN_WINDOWS=1
RUN_PARITY=1

for arg in "$@"; do
  case "$arg" in
    --skip-linux) RUN_LINUX=0 ;;
    --skip-swift) RUN_SWIFT=0 ;;
    --skip-windows) RUN_WINDOWS=0 ;;
    --skip-parity) RUN_PARITY=0 ;;
    --macos-only) RUN_LINUX=0; RUN_WINDOWS=0 ;;
    --linux-only) RUN_MACOS=0; RUN_SWIFT=0; RUN_WINDOWS=0 ;;
    -h|--help)
      echo "Usage: $0 [--skip-linux] [--skip-swift] [--skip-windows] [--skip-parity] [--macos-only] [--linux-only]"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

pass() { printf "PASS: %s\n" "$1"; }

# GitHub Actions uses current stable. An older local rustc hid the 1.100 Clippy failures.
need_rust="1.100.0"
have_rust="$(rustc --version | awk '{print $2}')"
if [[ "$(printf '%s\n' "$need_rust" "$have_rust" | sort -V | head -n 1)" != "$need_rust" ]]; then
  echo "Rust $have_rust is older than $need_rust. Run: rustup update" >&2
  exit 1
fi
echo "==> Rust $have_rust"

if [[ "$RUN_PARITY" -eq 1 ]]; then
  echo "==> Cross-platform UI screen parity"
  python3 scripts/check_screen_parity.py
  pass "screen parity"
fi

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
  if [[ -f linux-app/Cargo.toml ]]; then
    echo "==> linux-app: clippy & tests"
    cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings
    cargo test --manifest-path linux-app/Cargo.toml
    pass "linux-app clippy & tests"
  fi
fi

if [[ "$RUN_SWIFT" -eq 1 ]]; then
  echo "==> macOS: swift tests"
  cargo build --manifest-path scanner-core/Cargo.toml --lib
  mkdir -p scanner-core/target/current
  cp scanner-core/target/debug/libscanner_core.a scanner-core/target/current/libscanner_core.a
  swift test --package-path mac-app
  pass "macOS swift tests"
fi

if [[ "$RUN_WINDOWS" -eq 1 ]]; then
  echo "==> Windows: scanner-core clippy"
  rustup target add x86_64-pc-windows-gnu >/dev/null
  cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets --target x86_64-pc-windows-gnu -- -D warnings
  pass "Windows scanner-core clippy"
fi

if [[ "$RUN_LINUX" -eq 1 ]]; then
  LINUX_IMAGE="${LINUX_IMAGE:-rust:1.100-bookworm}"
  # Use the host CPU. An amd64 image on Apple Silicon runs under QEMU and can miss timing budgets.
  LINUX_PLATFORM="${LINUX_PLATFORM:-}"
  if [[ -z "$LINUX_PLATFORM" ]]; then
    case "$(uname -m)" in
      arm64|aarch64) LINUX_PLATFORM="linux/arm64" ;;
      x86_64) LINUX_PLATFORM="linux/amd64" ;;
    esac
  fi
  echo "==> Linux (Docker --rm, image=$LINUX_IMAGE, platform=${LINUX_PLATFORM:-default}): scanner-core tests & clippy"
  docker run --rm \
    ${LINUX_PLATFORM:+--platform "$LINUX_PLATFORM"} \
    -v "$ROOT:/work" \
    -w /work \
    -e CARGO_TARGET_DIR=/tmp/dd-linux-target \
    "$LINUX_IMAGE" \
    sh -c 'set -e; rustup component add clippy >/dev/null; cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings; cargo test --manifest-path scanner-core/Cargo.toml'
  pass "Linux scanner-core tests & clippy"
fi

echo "==> All selected local CI checks passed."
