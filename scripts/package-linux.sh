#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-0.1.0}"
DIST="${ROOT}/dist"
BIN="${ROOT}/linux-app/target/release/diamonddisk"
TOOLS="${DIST}/tools"

mkdir -p "${DIST}/linux" "${TOOLS}"

if [[ ! -x "${BIN}" ]]; then
  cargo build --release --manifest-path "${ROOT}/linux-app/Cargo.toml"
fi
cp "${BIN}" "${DIST}/linux/diamonddisk"
chmod +x "${DIST}/linux/diamonddisk"

need() {
  local name="$1" url="$2" dest="$3"
  if command -v "${name}" >/dev/null 2>&1; then
    command -v "${name}"
    return
  fi
  if [[ ! -x "${dest}" ]]; then
    curl -fsSL -o "${dest}" "${url}"
    chmod +x "${dest}"
  fi
  echo "${dest}"
}

HOST_ARCH="$(uname -m)"
case "${HOST_ARCH}" in
  x86_64) NFPM_ARCH="x86_64"; APPIMAGE_ARCH="x86_64"; NFPM_PKG_ARCH="amd64" ;;
  aarch64|arm64) NFPM_ARCH="arm64"; APPIMAGE_ARCH="aarch64"; NFPM_PKG_ARCH="arm64" ;;
  *) echo "unsupported arch ${HOST_ARCH}" >&2; exit 1 ;;
esac

if command -v nfpm >/dev/null 2>&1; then
  NFPM="$(command -v nfpm)"
else
  if [[ ! -x "${TOOLS}/nfpm" ]]; then
    curl -fsSL -o "${TOOLS}/nfpm.tgz" "https://github.com/goreleaser/nfpm/releases/download/v2.41.1/nfpm_2.41.1_Linux_${NFPM_ARCH}.tar.gz"
    tar -xzf "${TOOLS}/nfpm.tgz" -C "${TOOLS}" nfpm
    chmod +x "${TOOLS}/nfpm"
  fi
  NFPM="${TOOLS}/nfpm"
fi

export VERSION
export NFPM_PKG_ARCH
(
  cd "${ROOT}"
  "${NFPM}" package --config resources/linux/nfpm.yaml --packager deb --target "${DIST}/DiamondDisk-linux-x86_64.deb"
  "${NFPM}" package --config resources/linux/nfpm.yaml --packager rpm --target "${DIST}/DiamondDisk-linux-x86_64.rpm"
)

APPDIR="${DIST}/DiamondDisk.AppDir"
rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/bin"
cp "${DIST}/linux/diamonddisk" "${APPDIR}/usr/bin/diamonddisk"
cp "${ROOT}/resources/linux/com.diamonddisk.app.desktop" "${APPDIR}/com.diamonddisk.app.desktop"
cp "${ROOT}/resources/linux/diamonddisk.png" "${APPDIR}/com.diamonddisk.app.png"
cat > "${APPDIR}/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/diamonddisk" "$@"
EOF
chmod +x "${APPDIR}/AppRun"

APPIMAGE_TOOL="$(need appimagetool "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${APPIMAGE_ARCH}.AppImage" "${TOOLS}/appimagetool-${APPIMAGE_ARCH}.AppImage")"
export APPIMAGE_EXTRACT_AND_RUN=1
"${APPIMAGE_TOOL}" "${APPDIR}" "${DIST}/DiamondDisk-linux-x86_64.AppImage"

echo "PACKAGED ${DIST}/DiamondDisk-linux-x86_64.AppImage"
echo "PACKAGED ${DIST}/DiamondDisk-linux-x86_64.deb"
echo "PACKAGED ${DIST}/DiamondDisk-linux-x86_64.rpm"
