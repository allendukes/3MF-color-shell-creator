#!/bin/sh
# Builds "Color Shell.app" for this Mac. Pass "universal" for Apple silicon + Intel.
set -eu
cd "$(dirname "$0")"
APP="dist/Color Shell.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"

if [ "${1:-}" = universal ]; then
    rustup target add aarch64-apple-darwin x86_64-apple-darwin
    cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin
    lipo -create -output "$APP/Contents/MacOS/color-shell" \
        target/aarch64-apple-darwin/release/color-shell \
        target/x86_64-apple-darwin/release/color-shell
else
    cargo build --release --locked
    cp target/release/color-shell "$APP/Contents/MacOS/color-shell"
fi

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Color Shell</string>
    <key>CFBundleIdentifier</key><string>local.color-shell</string>
    <key>CFBundleExecutable</key><string>color-shell</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.1.0</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

codesign --force --sign - "$APP"
echo "Built $APP"
