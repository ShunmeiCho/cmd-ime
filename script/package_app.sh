#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-$(cat "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/VERSION")}"
APP_NAME="CmdIME"
BUNDLE_ID="com.shunmei.cmd-ime"
MIN_SYSTEM_VERSION="13.0"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
RELEASE_DIR="$DIST_DIR/release"
APP_BUNDLE="$RELEASE_DIR/$APP_NAME.app"
APP_CONTENTS="$APP_BUNDLE/Contents"
APP_MACOS="$APP_CONTENTS/MacOS"
APP_RESOURCES="$APP_CONTENTS/Resources"
INFO_PLIST="$APP_CONTENTS/Info.plist"
ZIP_PATH="$DIST_DIR/$APP_NAME-$VERSION.zip"
ICON_SOURCE="$ROOT_DIR/Assets/AppIcon.icns"
ALLOW_UNNOTARIZED="${CMDIME_ALLOW_UNNOTARIZED:-0}"
SKIP_NOTARIZE="${CMDIME_SKIP_NOTARIZE:-0}"
NOTARY_PROFILE="${CMDIME_NOTARY_PROFILE:-cmd-ime-notary}"

find_codesign_identity() {
  local pattern="$1"
  security find-identity -p codesigning -v 2>/dev/null \
    | awk -F'"' -v pattern="$pattern" '$0 ~ pattern {print $2; found=1; exit} END {exit found ? 0 : 1}'
}

default_codesign_identity() {
  if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
    printf "%s" "$CODESIGN_IDENTITY"
    return
  fi

  find_codesign_identity '"Developer ID Application:' \
    || find_codesign_identity '"Apple Development:'
}

CODESIGN_IDENTITY="$(default_codesign_identity)"
CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"

is_developer_id_identity() {
  [[ "$CODESIGN_IDENTITY" == Developer\ ID\ Application:* ]]
}

require_distribution_signing() {
  if is_developer_id_identity; then
    return
  fi

  if [[ "$ALLOW_UNNOTARIZED" == "1" ]]; then
    echo "warning: packaging an unnotarized preview build; label the GitHub release clearly." >&2
    return
  fi

  cat >&2 <<EOF
error: release packaging requires a Developer ID Application signing identity.

Current identity: $CODESIGN_IDENTITY

Install a Developer ID Application certificate for a notarized release, or set
CMDIME_ALLOW_UNNOTARIZED=1 to create an explicitly labelled unnotarized preview.
EOF
  exit 65
}

codesign_path() {
  local path="$1"
  local args=(--force --sign "$CODESIGN_IDENTITY")
  if [[ "$CODESIGN_IDENTITY" == Developer\ ID\ Application:* ]]; then
    args+=(--options runtime --timestamp)
    # The hardened runtime needs this to send Apple Events to a terminal (Program Rules).
    [[ "$path" == "$APP_BUNDLE" ]] && args+=(--entitlements "$ROOT_DIR/script/CmdIME.entitlements")
  else
    args+=(--timestamp=none)
  fi

  codesign "${args[@]}" "$path"
}

require_notarization_tools() {
  xcrun --find notarytool >/dev/null
  xcrun --find stapler >/dev/null
}

notarize_app() {
  if ! is_developer_id_identity; then
    echo "warning: skipping notarization because this is not a Developer ID build." >&2
    return
  fi

  if [[ "$SKIP_NOTARIZE" == "1" ]]; then
    echo "warning: skipping notarization because CMDIME_SKIP_NOTARIZE=1." >&2
    return
  fi

  require_notarization_tools
  echo "Submitting $ZIP_PATH for notarization with keychain profile '$NOTARY_PROFILE'..." >&2
  xcrun notarytool submit "$ZIP_PATH" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$APP_BUNDLE"
  xcrun stapler validate "$APP_BUNDLE"

  rm -f "$ZIP_PATH"
  ditto -c -k --keepParent "$APP_BUNDLE" "$ZIP_PATH"
  spctl --assess --type execute --verbose=4 "$APP_BUNDLE"
}

require_distribution_signing

rm -rf "$RELEASE_DIR" "$ZIP_PATH"
mkdir -p "$APP_MACOS" "$APP_RESOURCES"

# SwiftPM in Swift 6.4 records the deployment target as the linked SDK version. macOS then
# renders the app in its macOS 13 compatibility appearance (flat materials, old shadows).
# Record the real SDK version; MIN_MACOS must match the platform in Package.swift.
MIN_MACOS="13.0"
SDK_VERSION="$(xcrun --sdk macosx --show-sdk-version)"
LINK_FLAGS=(-Xlinker -platform_version -Xlinker macos -Xlinker "$MIN_MACOS" -Xlinker "$SDK_VERSION")

# The app links the Rust core; crates/BUILDING.md says what that needs.
"$ROOT_DIR/script/build_rust_core.sh"

swift build -c release --product "$APP_NAME" "${LINK_FLAGS[@]}"
swift build -c release --product keyboardctl "${LINK_FLAGS[@]}"
BUILD_BIN_DIR="$(swift build -c release --show-bin-path)"

LINKED_SDK="$(vtool -show-build "$BUILD_BIN_DIR/$APP_NAME" | awk '$1 == "sdk" { print $2; exit }')"
if [[ "$LINKED_SDK" != "$SDK_VERSION" ]]; then
  echo "error: $APP_NAME records SDK $LINKED_SDK, expected $SDK_VERSION" >&2
  exit 1
fi

cp "$BUILD_BIN_DIR/$APP_NAME" "$APP_MACOS/$APP_NAME"
cp "$BUILD_BIN_DIR/keyboardctl" "$APP_MACOS/keyboardctl"
# What goes out has the core in it that was built above.
"$ROOT_DIR/script/check_linked_core.sh" "$APP_MACOS/$APP_NAME" "$APP_MACOS/keyboardctl" >&2
ln -s "../MacOS/keyboardctl" "$APP_RESOURCES/keyboardctl"
chmod +x "$APP_MACOS/$APP_NAME" "$APP_MACOS/keyboardctl"
if [[ -f "$ICON_SOURCE" ]]; then
  cp "$ICON_SOURCE" "$APP_RESOURCES/AppIcon.icns"
fi
# The licenses of the libraries in the Rust core ask to go with every copy.
cp "$ROOT_DIR/crates/THIRD-PARTY-LICENSES" "$APP_RESOURCES/THIRD-PARTY-LICENSES"

# SwiftUI's default localization lookup uses Bundle.main, not Bundle.module.
# Compile catalogs into the assembled app before signing (also works with SwiftPM
# versions that merely copy .xcstrings into their resource bundle).
for catalog in "$ROOT_DIR"/Sources/CmdIME/Resources/*.xcstrings; do
  xcrun xcstringstool compile "$catalog" --output-directory "$APP_RESOURCES"
done

cat >"$INFO_PLIST" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleLocalizations</key>
  <array>
    <string>en</string>
    <string>zh-Hans</string>
    <string>ja</string>
  </array>
  <key>CFBundleExecutable</key>
  <string>$APP_NAME</string>
  <key>CFBundleIdentifier</key>
  <string>$BUNDLE_ID</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleName</key>
  <string>$APP_NAME</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.utilities</string>
  <key>LSUIElement</key>
  <true/>
  <key>LSMinimumSystemVersion</key>
  <string>$MIN_SYSTEM_VERSION</string>
  <key>NSHumanReadableCopyright</key>
  <string>Copyright © 2026 Shunmei Cho</string>
  <key>NSAppleEventsUsageDescription</key>
  <string>CmdIME asks your terminal which program runs in its tab in front, to apply your program rules. It never asks for what is on the screen.</string>
  <key>NSInputMonitoringUsageDescription</key>
  <string>CmdIME listens for your configured keyboard shortcuts to switch input sources.</string>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
  <key>UTExportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>com.shunmei.cmd-ime.app-reference</string>
      <key>UTTypeDescription</key>
      <string>CmdIME app reference</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.data</string>
      </array>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>com.shunmei.cmd-ime.app-rule</string>
      <key>UTTypeDescription</key>
      <string>CmdIME app rule</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.data</string>
      </array>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>com.shunmei.cmd-ime.website-rule</string>
      <key>UTTypeDescription</key>
      <string>CmdIME website rule</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.data</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

codesign_path "$APP_MACOS/keyboardctl"
codesign_path "$APP_BUNDLE"
codesign --verify --strict "$APP_MACOS/keyboardctl"
codesign --verify --strict "$APP_BUNDLE"
plutil -lint "$INFO_PLIST"
ditto -c -k --keepParent "$APP_BUNDLE" "$ZIP_PATH"
notarize_app
shasum -a 256 "$ZIP_PATH"
# Published next to the zip so script/install.sh can verify without a pinned checksum.
(cd "$(dirname "$ZIP_PATH")" && shasum -a 256 "$(basename "$ZIP_PATH")" >"$(basename "$ZIP_PATH").sha256")
# A fixed-name copy for releases/latest/download/CmdIME.zip links (the website); install and update use the versioned zip.
cp "$ZIP_PATH" "$DIST_DIR/$APP_NAME.zip"

echo "$ZIP_PATH"
