#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
APP_BUNDLE="${DIST_DIR}/DevPanel.app"
CONTENTS="${APP_BUNDLE}/Contents"
MACOS_DIR="${CONTENTS}/MacOS"
RESOURCES_DIR="${CONTENTS}/Resources"
ICONSET_DIR="${DIST_DIR}/DevPanel.iconset"
ICON_MASTER="${ROOT_DIR}/assets/DevPanel-1024.png"
ICNS_OUT="${RESOURCES_DIR}/DevPanel.icns"
SIGN_IDENTITY="${CODESIGN_IDENTITY:--}"

echo "==> Building Release binaries (DevPanel + devpanel-mcp)..."
CARGO_HOME_DIR="${CARGO_HOME:-${HOME}/.cargo}"
RUSTFLAGS="--remap-path-prefix=${ROOT_DIR}=/devpanel --remap-path-prefix=${CARGO_HOME_DIR}=/cargo --remap-path-prefix=${HOME}=/home ${RUSTFLAGS:-}" \
  cargo build --release --workspace --manifest-path "${ROOT_DIR}/Cargo.toml"

echo "==> Generating macOS .icns icon..."
python3 "${ROOT_DIR}/scripts/generate-icon.py" "${ICON_MASTER}"
rm -rf "${ICONSET_DIR}"
mkdir -p "${ICONSET_DIR}"
for size in 16 32 128 256 512; do
  sips -z "${size}" "${size}" "${ICON_MASTER}" --out "${ICONSET_DIR}/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "${double}" "${double}" "${ICON_MASTER}" --out "${ICONSET_DIR}/icon_${size}x${size}@2x.png" >/dev/null
done

echo "==> Assembling ${APP_BUNDLE}..."
rm -rf "${APP_BUNDLE}"
mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}"
iconutil -c icns "${ICONSET_DIR}" -o "${ICNS_OUT}"
rm -rf "${ICONSET_DIR}"

COPYFILE_DISABLE=1 cp "${ROOT_DIR}/assets/Info.plist" "${CONTENTS}/Info.plist"
COPYFILE_DISABLE=1 cp "${ROOT_DIR}/target/release/DevPanel" "${MACOS_DIR}/DevPanel"
COPYFILE_DISABLE=1 cp "${ROOT_DIR}/target/release/devpanel-mcp" "${MACOS_DIR}/devpanel-mcp"
chmod 755 "${MACOS_DIR}/DevPanel" "${MACOS_DIR}/devpanel-mcp"
printf "APPL????" > "${CONTENTS}/PkgInfo"
xattr -cr "${APP_BUNDLE}" 2>/dev/null || true

echo "==> Validating Info.plist..."
plutil -lint "${CONTENTS}/Info.plist"

echo "==> Signing bundle (identity: ${SIGN_IDENTITY})..."
if [[ "${SIGN_IDENTITY}" == "-" ]]; then
  codesign --force --sign - --entitlements "${ROOT_DIR}/assets/DevPanel.entitlements" "${MACOS_DIR}/devpanel-mcp"
  codesign --force --deep --sign - --entitlements "${ROOT_DIR}/assets/DevPanel.entitlements" "${APP_BUNDLE}"
else
  codesign --force --options runtime --timestamp --sign "${SIGN_IDENTITY}" --entitlements "${ROOT_DIR}/assets/DevPanel.entitlements" "${MACOS_DIR}/devpanel-mcp"
  codesign --force --deep --options runtime --timestamp --sign "${SIGN_IDENTITY}" --entitlements "${ROOT_DIR}/assets/DevPanel.entitlements" "${APP_BUNDLE}"
fi

echo "==> Verifying bundle signature..."
codesign --verify --deep --strict --verbose=2 "${APP_BUNDLE}"

echo "==> Packaged successfully:"
echo "    App: ${APP_BUNDLE}"
echo "    MCP: ${MACOS_DIR}/devpanel-mcp"
