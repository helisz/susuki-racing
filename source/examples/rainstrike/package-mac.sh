#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."
node examples/rainstrike/art.js
cargo build --locked --release --example rainstrike
app="out/Rainstrike.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "${CARGO_TARGET_DIR:-target}/release/examples/rainstrike" "$app/Contents/MacOS/Rainstrike"
cp -R examples/rainstrike/art "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Rainstrike</string>
<key>CFBundleIdentifier</key><string>local.snowdrop.rainstrike</string>
<key>CFBundleExecutable</key><string>Rainstrike</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --strict "$app"
