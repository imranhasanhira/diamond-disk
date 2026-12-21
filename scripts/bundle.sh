#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE="${1:-debug}"
APP_DIR="${ROOT_DIR}/build/DiamondDisk.app"
CONTENTS="${APP_DIR}/Contents"
MACOS_DIR="${CONTENTS}/MacOS"
RESOURCES_DIR="${CONTENTS}/Resources"
LAUNCH_DAEMONS_DIR="${CONTENTS}/Library/LaunchDaemons"
HELPER_DIR="${CONTENTS}/Library/HelperTools"

if [[ "${MODE}" == "release" ]]; then
    if [[ -d "${ROOT_DIR}/mac-app/.build/out/Products/Release" ]]; then
        BIN_DIR="${ROOT_DIR}/mac-app/.build/out/Products/Release"
    elif [[ -d "${ROOT_DIR}/mac-app/.build/apple/Products/Release" ]]; then
        BIN_DIR="${ROOT_DIR}/mac-app/.build/apple/Products/Release"
    else
        BIN_DIR="${ROOT_DIR}/mac-app/.build/release"
    fi
else
    if [[ -d "${ROOT_DIR}/mac-app/.build/out/Products/Debug" ]]; then
        BIN_DIR="${ROOT_DIR}/mac-app/.build/out/Products/Debug"
    else
        BIN_DIR="${ROOT_DIR}/mac-app/.build/debug"
    fi
fi

echo "==> Assembling ${APP_DIR} (${MODE})"
rm -rf "${APP_DIR}"
mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}" "${LAUNCH_DAEMONS_DIR}" "${HELPER_DIR}"

cp "${BIN_DIR}/DiamondDisk" "${MACOS_DIR}/DiamondDisk"
if [[ -f "${BIN_DIR}/DiamondDiskHelper" ]]; then
    cp "${BIN_DIR}/DiamondDiskHelper" "${HELPER_DIR}/DiamondDiskHelper"
fi

if [[ "${MODE}" == "release" ]]; then
    strip -x "${MACOS_DIR}/DiamondDisk"
    if [[ -f "${HELPER_DIR}/DiamondDiskHelper" ]]; then
        strip -x "${HELPER_DIR}/DiamondDiskHelper"
    fi
fi

cp "${ROOT_DIR}/resources/Info.plist" "${CONTENTS}/Info.plist"
if [[ -f "${ROOT_DIR}/resources/com.diamonddisk.app.helper.plist" ]]; then
    cp "${ROOT_DIR}/resources/com.diamonddisk.app.helper.plist" "${LAUNCH_DAEMONS_DIR}/com.diamonddisk.app.helper.plist"
fi

if [[ -f "${ROOT_DIR}/resources/AppIcon.icns" ]]; then
    cp "${ROOT_DIR}/resources/AppIcon.icns" "${RESOURCES_DIR}/AppIcon.icns"
elif [[ -d "${ROOT_DIR}/resources/AppIcon.iconset" ]]; then
    iconutil -c icns "${ROOT_DIR}/resources/AppIcon.iconset" -o "${RESOURCES_DIR}/AppIcon.icns" || \
        echo "WARN: iconutil failed (run outside sandbox to embed AppIcon.icns)"
fi

echo "==> Built ${APP_DIR}"
ls -lh "${MACOS_DIR}/DiamondDisk"
if [[ -f "${HELPER_DIR}/DiamondDiskHelper" ]]; then
    ls -lh "${HELPER_DIR}/DiamondDiskHelper"
fi
du -sh "${APP_DIR}"
