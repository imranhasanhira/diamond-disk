#!/usr/bin/env bash
set -euo pipefail

APP_PATH="${1:-build/DiamondDisk.app}"
MAIN_BIN="${APP_PATH}/Contents/MacOS/DiamondDisk"
HELPER_BIN="${APP_PATH}/Contents/Library/HelperTools/DiamondDiskHelper"

FAILED=0
echo "=== DiamondDisk Offline Privacy Audit ==="

if [[ ! -f "${MAIN_BIN}" ]]; then
    echo "FAIL: Missing ${MAIN_BIN}"
    exit 1
fi

# 1. Check entitlements for network keys
if command -v codesign >/dev/null 2>&1; then
    ENTS="$(codesign -d --entitlements - "${APP_PATH}" 2>/dev/null || true)"
    if echo "${ENTS}" | grep -qE "com\.apple\.security\.network\.(client|server)"; then
        echo "FAIL: Network entitlement detected in ${APP_PATH}"
        FAILED=1
    else
        echo "PASS: Zero network entitlements"
    fi
fi

# 2. Check undefined symbols for direct network API imports
check_symbols() {
    local bin="$1"
    if [[ ! -f "${bin}" ]]; then
        return 0
    fi
    local matches
    matches="$(nm -u "${bin}" 2>/dev/null | grep -E "NSURLSession|CFNetwork|NWConnection|getaddrinfo|CFStreamCreatePairWithSocket" || true)"
    if [[ -n "${matches}" ]]; then
        echo "FAIL: Network imports found in ${bin}:"
        echo "${matches}"
        FAILED=1
    else
        echo "PASS: Zero direct network imports in $(basename "${bin}")"
    fi
}

check_symbols "${MAIN_BIN}"
check_symbols "${HELPER_BIN}"

# 3. Runtime socket check if running
PID="$(pgrep -f "${MAIN_BIN}" | head -n 1 || true)"
if [[ -n "${PID}" ]]; then
    SOCKETS="$(lsof -i -a -p "${PID}" 2>/dev/null || true)"
    if [[ -n "${SOCKETS}" ]]; then
        echo "FAIL: Active network sockets detected for PID ${PID}:"
        echo "${SOCKETS}"
        FAILED=1
    else
        echo "PASS: Zero active network sockets for PID ${PID}"
    fi
else
    echo "INFO: App not currently running; skipped runtime lsof socket check"
fi

if [[ "${FAILED}" -ne 0 ]]; then
    echo "Privacy audit FAILED"
    exit 1
fi
echo "Privacy audit PASSED"
