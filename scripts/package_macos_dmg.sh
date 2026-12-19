#!/usr/bin/env bash
set -euo pipefail

APP_NAME="Block Blast Assistant"
EXEC_NAME="block-blast-assistant"
ARM64_BIN="${1:-target/aarch64-apple-darwin/release/${EXEC_NAME}}"
X64_BIN="${2:-target/x86_64-apple-darwin/release/${EXEC_NAME}}"
OUT_DMG="${3:-dist/block-blast-assistant-macos-universal.dmg}"

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

APP_DIR="${WORK_DIR}/${APP_NAME}.app"
CONTENTS_DIR="${APP_DIR}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"

mkdir -p "$MACOS_DIR" "$RESOURCES_DIR" "$(dirname "$OUT_DMG")"

# 1. 合併 Apple Silicon 與 Intel 二進位檔為 Universal Binary
lipo -create "$ARM64_BIN" "$X64_BIN" -output "${MACOS_DIR}/${EXEC_NAME}"
chmod +x "${MACOS_DIR}/${EXEC_NAME}"

# 2. 複製 Info.plist
cp "assets/macos/Info.plist" "${CONTENTS_DIR}/Info.plist"

# 3. 由 SVG 產生 AppIcon.icns
ICON_PNG="${WORK_DIR}/icon-1024.png"
ICONSET_DIR="${WORK_DIR}/AppIcon.iconset"
mkdir -p "$ICONSET_DIR"
rsvg-convert -w 1024 -h 1024 "assets/app-icon.svg" -o "$ICON_PNG"
sips -z 16 16     "$ICON_PNG" --out "${ICONSET_DIR}/icon_16x16.png" >/dev/null
sips -z 32 32     "$ICON_PNG" --out "${ICONSET_DIR}/icon_16x16@2x.png" >/dev/null
sips -z 32 32     "$ICON_PNG" --out "${ICONSET_DIR}/icon_32x32.png" >/dev/null
sips -z 64 64     "$ICON_PNG" --out "${ICONSET_DIR}/icon_32x32@2x.png" >/dev/null
sips -z 128 128   "$ICON_PNG" --out "${ICONSET_DIR}/icon_128x128.png" >/dev/null
sips -z 256 256   "$ICON_PNG" --out "${ICONSET_DIR}/icon_128x128@2x.png" >/dev/null
sips -z 256 256   "$ICON_PNG" --out "${ICONSET_DIR}/icon_256x256.png" >/dev/null
sips -z 512 512   "$ICON_PNG" --out "${ICONSET_DIR}/icon_256x256@2x.png" >/dev/null
sips -z 512 512   "$ICON_PNG" --out "${ICONSET_DIR}/icon_512x512.png" >/dev/null
cp "$ICON_PNG" "${ICONSET_DIR}/icon_512x512@2x.png"
iconutil -c icns "$ICONSET_DIR" -o "${RESOURCES_DIR}/AppIcon.icns"
test -s "${RESOURCES_DIR}/AppIcon.icns"
touch "$APP_DIR"

# 4. 程式碼簽章：有提供憑證身分時鎖定 Designated Requirement（保留跨版本 TCC 授權），否則回退 Ad-hoc
if [[ -n "${MACOS_CODESIGN_IDENTITY:-}" ]]; then
  BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "${CONTENTS_DIR}/Info.plist" 2>/dev/null || echo 'io.github.avery11111101.block-blast-assistant')"
  CODESIGN_ARGS=(--force --deep --sign "$MACOS_CODESIGN_IDENTITY" --timestamp=none)
  if [[ -n "${MACOS_CODESIGN_KEYCHAIN:-}" ]]; then
    CODESIGN_ARGS+=(--keychain "$MACOS_CODESIGN_KEYCHAIN")
  fi
  if [[ -n "${MACOS_CODESIGN_CERT_HASH:-}" ]]; then
    CERT_HASH="$(echo "$MACOS_CODESIGN_CERT_HASH" | tr -d ':' | tr '[:lower:]' '[:upper:]')"
    REQ="=designated => identifier \"${BUNDLE_ID}\" and certificate leaf = H\"${CERT_HASH}\""
    echo "使用固定憑證簽章並鎖定 Designated Requirement: ${REQ}"
    CODESIGN_ARGS+=(-r "$REQ")
  else
    echo "使用固定憑證簽章（未指定 CERT_HASH，沿用預設 DR）"
  fi
  codesign "${CODESIGN_ARGS[@]}" "$APP_DIR"
  codesign --verify --verbose=2 "$APP_DIR"
  codesign --display -r - "$APP_DIR"
else
  echo "未提供 MACOS_CODESIGN_IDENTITY，改用 Ad-hoc 簽章（更新版本後 macOS 需重新授權）..."
  codesign --force --deep --sign - "$APP_DIR" || true
fi

# 5. 將 SVG 背景圖轉為高解析度 PNG 並打包 DMG（左側 App、右側 Applications 捷徑）
BG_PNG="${WORK_DIR}/dmg-background.png"
rsvg-convert -w 660 -h 420 "assets/dmg-background.svg" -o "$BG_PNG"

rm -f "$OUT_DMG"
if command -v create-dmg >/dev/null 2>&1; then
  create-dmg \
    --volname "$APP_NAME" \
    --background "$BG_PNG" \
    --window-pos 200 120 \
    --window-size 660 420 \
    --icon-size 96 \
    --icon "${APP_NAME}.app" 175 215 \
    --hide-extension "${APP_NAME}.app" \
    --app-drop-link 485 215 \
    --no-internet-enable \
    "$OUT_DMG" \
    "$APP_DIR" || {
      echo "⚠️ create-dmg 無法在無頭環境套用 Finder 版面，改用 hdiutil 建立標準 DMG..."
      DMG_SRC="${WORK_DIR}/dmg-src"
      mkdir -p "$DMG_SRC/.background"
      cp -R "$APP_DIR" "$DMG_SRC/"
      ln -s /Applications "${DMG_SRC}/Applications"
      cp "$BG_PNG" "${DMG_SRC}/.background/background.png"
      hdiutil create -volname "$APP_NAME" -srcfolder "$DMG_SRC" -ov -format UDZO "$OUT_DMG"
    }
else
  DMG_SRC="${WORK_DIR}/dmg-src"
  mkdir -p "$DMG_SRC/.background"
  cp -R "$APP_DIR" "$DMG_SRC/"
  ln -s /Applications "${DMG_SRC}/Applications"
  cp "$BG_PNG" "${DMG_SRC}/.background/background.png"
  hdiutil create -volname "$APP_NAME" -srcfolder "$DMG_SRC" -ov -format UDZO "$OUT_DMG"
fi

ls -lh "$OUT_DMG"
