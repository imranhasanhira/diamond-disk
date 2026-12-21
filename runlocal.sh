#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${ROOT_DIR}"

cargo build --manifest-path scanner-core/Cargo.toml --release --lib
mkdir -p scanner-core/target/current
cp scanner-core/target/release/libscanner_core.a scanner-core/target/current/libscanner_core.a
swift build --package-path mac-app -c release
bash scripts/bundle.sh release

osascript -e 'quit app "DiamondDisk"' >/dev/null 2>&1 || true
open "${ROOT_DIR}/build/DiamondDisk.app"
