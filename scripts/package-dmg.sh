#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
APP_BUNDLE="${DIST_DIR}/DevPanel.app"
VERSION="$(grep -m1 '^version = ' "${ROOT_DIR}/Cargo.toml" | cut -d'"' -f2)"
ARCH="$(uname -m)"
DMG_STAGING="${DIST_DIR}/dmg_staging"
DMG_OUT="${DIST_DIR}/DevPanel-${VERSION}-macos-${ARCH}.dmg"
SHA_OUT="${DMG_OUT}.sha256"

if [[ ! -d "${APP_BUNDLE}" ]]; then
  echo "==> DevPanel.app not found; running scripts/package-macos.sh first..."
  "${ROOT_DIR}/scripts/package-macos.sh"
fi

echo "==> Preparing DMG staging directory..."
rm -rf "${DMG_STAGING}" "${DMG_OUT}" "${SHA_OUT}"
mkdir -p "${DMG_STAGING}"
COPYFILE_DISABLE=1 cp -R "${APP_BUNDLE}" "${DMG_STAGING}/DevPanel.app"
ln -s /Applications "${DMG_STAGING}/Applications"

echo "==> Building compressed UDZO DMG (${DMG_OUT})..."
hdiutil create \
  -volname "DevPanel ${VERSION}" \
  -srcfolder "${DMG_STAGING}" \
  -ov \
  -format UDZO \
  -imagekey zlib-level=9 \
  "${DMG_OUT}" >/dev/null

rm -rf "${DMG_STAGING}"

echo "==> Verifying DMG integrity..."
hdiutil verify "${DMG_OUT}" >/dev/null

shasum -a 256 "${DMG_OUT}" > "${SHA_OUT}"

echo "==> DMG ready:"
ls -lh "${DMG_OUT}" "${SHA_OUT}"
cat "${SHA_OUT}"
