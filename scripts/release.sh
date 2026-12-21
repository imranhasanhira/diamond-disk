#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_DIR="${ROOT_DIR}/build/DiamondDisk.app"
DMG_PATH="${ROOT_DIR}/build/DiamondDisk.dmg"
STAGE_DIR="${ROOT_DIR}/build/dmg_stage"
NOTARY_PROFILE="${NOTARY_PROFILE:-notary-profile}"

echo "==> 1. Building Universal release"
just build-release
bash "${ROOT_DIR}/scripts/bundle.sh" release

echo "==> 2. Signing app bundle"
bash "${ROOT_DIR}/scripts/sign.sh" "${APP_DIR}"

echo "==> 3. Packaging DMG"
rm -rf "${STAGE_DIR}" "${DMG_PATH}"
mkdir -p "${STAGE_DIR}"
cp -R "${APP_DIR}" "${STAGE_DIR}/DiamondDisk.app"
ln -s /Applications "${STAGE_DIR}/Applications"
if [[ -f "${APP_DIR}/Contents/Resources/AppIcon.icns" ]]; then
    cp "${APP_DIR}/Contents/Resources/AppIcon.icns" "${STAGE_DIR}/.VolumeIcon.icns"
fi
hdiutil create -volname "DiamondDisk" -srcfolder "${STAGE_DIR}" -ov -format UDZO "${DMG_PATH}"

echo "==> 4. Notarizing DMG"
xcrun notarytool submit "${DMG_PATH}" --keychain-profile "${NOTARY_PROFILE}" --wait

echo "==> 5. Stapling & Gatekeeper check"
xcrun stapler staple "${DMG_PATH}"
spctl --assess --type open --context context:primary-signature -vv "${DMG_PATH}"

echo "==> 6. Bundle size report"
du -sh "${APP_DIR}"
ls -lh "${DMG_PATH}"
