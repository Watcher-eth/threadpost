#!/bin/sh
# sh deploy/mac-app.sh BINARY OUTPUT_DIRECTORY
set -eu
app="$2/Collab.app"
test ! -e "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
icons=$(mktemp -d)
xcrun swift deploy/icon.swift "$icons/Collab.iconset"
iconutil -c icns "$icons/Collab.iconset" -o "$app/Contents/Resources/Collab.icns"
cp "$1" "$app/Contents/MacOS/Collab"
chmod 755 "$app/Contents/MacOS/Collab"
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml | cut -d- -f1)
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIconFile</key><string>Collab</string>
<key>CFBundleName</key><string>Collab</string>
<key>CFBundleIdentifier</key><string>org.collabcore.setup</string>
<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>org.collabcore.join</string><key>CFBundleURLSchemes</key><array><string>collabcore</string></array></dict></array>
<key>CFBundleExecutable</key><string>Collab</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>0.8.4</string>
<key>CFBundleShortVersionString</key><string>$version</string>
</dict></plist>
EOF
codesign --force --options runtime --sign - "$app"
codesign --verify --strict "$app"
