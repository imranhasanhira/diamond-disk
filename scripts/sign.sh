#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_DIR="${1:-${ROOT_DIR}/build/DiamondDisk.app}"
IDENTITY="${CODESIGN_IDENTITY:-Developer ID Application}"
ENTS="${ROOT_DIR}/resources/DiamondDisk.entitlements"

echo "==> Signing inside-out: ${APP_DIR}"
HELPER="${APP_DIR}/Contents/Library/HelperTools/DiamondDiskHelper"
MAIN="${APP_DIR}/Contents/MacOS/DiamondDisk"

if [[ -f "${HELPER}" ]]; then
    codesign --force --options runtime --timestamp --sign "${IDENTITY}" "${HELPER}"
fi

codesign --force --options runtime --timestamp --entitlements "${ENTS}" --sign "${IDENTITY}" "${MAIN}"
codesign --force --options runtime --timestamp --entitlements "${ENTS}" --sign "${IDENTITY}" "${APP_DIR}"

echo "==> Verifying signature"
codesign --verify --deep --strict --verbose=2 "${APP_DIR}"
