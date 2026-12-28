#!/bin/sh
# Builds macos/build/AIRoute.app (arm64) with Command Line Tools only, then runs the self-check.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
out="$here/build"
app="$out/AIRoute.app"
# SwiftUI's @State is a macro in the 27 SDK and its plugin ships only with Xcode; the 26.5 SDK still has the
# property wrapper. Liquid Glass renders natively on macOS 27 with it.
sdk=${SDKROOT_APP:-/Library/Developer/CommandLineTools/SDKs/MacOSX26.5.sdk}
PATH="$HOME/.cargo/bin:$PATH"

[ -d "$sdk" ] || { echo "SDK not found: $sdk" >&2; exit 1; }
singbox="$root/src-tauri/binaries/sing-box-aarch64-apple-darwin"
[ -f "$singbox" ] || { echo "missing $singbox" >&2; exit 1; }

# SKIP_CARGO=1 reuses the last backend binary while only the UI changes
[ -n "${SKIP_CARGO:-}" ] || cargo build --release --manifest-path "$root/mac-backend/Cargo.toml"
backend="${CARGO_TARGET_DIR:-$root/target}/release/airoute-backend"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/mac-backend/Cargo.toml" | head -1)

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
swiftc -sdk "$sdk" -target arm64-apple-macos26.0 -swift-version 5 -O -whole-module-optimization \
    -parse-as-library -o "$app/Contents/MacOS/AIRoute" "$here"/Sources/*.swift

swiftc -sdk "$sdk" -o "$out/make-icon" "$here/tools/MakeIcon.swift"
"$out/make-icon" "$out/AIRoute.iconset"
iconutil -c icns "$out/AIRoute.iconset" -o "$app/Contents/Resources/AIRoute.icns"

cp "$backend" "$app/Contents/MacOS/airoute-backend"
cp "$singbox" "$app/Contents/MacOS/sing-box"
chmod 755 "$app/Contents/MacOS/"*

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.airoute.mac</string>
  <key>CFBundleName</key><string>AIRoute</string>
  <key>CFBundleExecutable</key><string>AIRoute</string>
  <key>CFBundleIconFile</key><string>AIRoute</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>ru</string>
  <key>CFBundleLocalizations</key><array><string>ru</string></array>
  <key>LSMinimumSystemVersion</key><string>26.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>AIRoute</string>
</dict></plist>
PLIST

# nested binaries first, then the bundle (ad-hoc)
codesign --force --sign - "$app/Contents/MacOS/sing-box"
codesign --force --sign - "$app/Contents/MacOS/airoute-backend"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

"$app/Contents/MacOS/AIRoute" --self-check "$root/docs/mac/sample-events.jsonl"
echo "built $app"
