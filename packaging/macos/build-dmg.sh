#!/bin/bash
# Builds dist/Vibes-<version>-macOS.dmg: a universal (Apple silicon + Intel) Vibes.app,
# ad-hoc signed, next to a shortcut to Applications.
# Usage: packaging/macos/build-dmg.sh [version label]   e.g. 0.1.0-alpha.1
set -euo pipefail
cd "$(dirname "$0")/../.."

VERSION="${1:-$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)}"
SHORT="${VERSION%%-*}"
OUT=dist
APP="$OUT/Vibes.app"
DMG="$OUT/Vibes-$VERSION-macOS.dmg"

command -v cargo >/dev/null || export PATH="$(brew --prefix rustup)/bin:$PATH"
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null

export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

rm -rf "$APP" "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/Vibes" \
    target/aarch64-apple-darwin/release/vibes target/x86_64-apple-darwin/release/vibes

# Icon: every size macOS asks for, made from assets/icon.png
SET="$(mktemp -d)/Vibes.iconset"
mkdir -p "$SET"
for s in 16 32 128 256 512; do
    sips -z $s $s assets/icon.png --out "$SET/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2))
    sips -z $d $d assets/icon.png --out "$SET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/Vibes.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Vibes</string>
    <key>CFBundleDisplayName</key><string>Vibes</string>
    <key>CFBundleIdentifier</key><string>io.github.alliedvera.vibes</string>
    <key>CFBundleExecutable</key><string>Vibes</string>
    <key>CFBundleIconFile</key><string>Vibes</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$SHORT</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Audio</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.audio</string>
                <string>public.mp3</string>
                <string>public.mpeg-4-audio</string>
                <string>org.xiph.flac</string>
                <string>com.microsoft.waveform-audio</string>
                <string>public.aiff-audio</string>
                <string>com.apple.coreaudio-format</string>
                <string>org.xiph.ogg-audio</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$APP"

STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Vibes $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG" >/dev/null
rm -rf "$STAGE"

echo "$DMG"
