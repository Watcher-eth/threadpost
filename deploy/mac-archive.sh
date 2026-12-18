#!/bin/sh
# sh deploy/mac-archive.sh RELEASE_DIRECTORY OUTPUT.xcarchive
set -eu
d=$1
archive=$2
test ! -e "$archive"
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml | cut -d- -f1)
apps="$archive/Products/Applications"
mkdir -p "$apps"
lipo -create "$d/collab-v$version-macos-arm64" "$d/collab-v$version-macos-x86_64" -output "$archive/universal"
sh deploy/mac-app.sh "$archive/universal" "$apps"
unlink "$archive/universal"
cat > "$archive/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>ArchiveVersion</key><integer>2</integer>
<key>Name</key><string>Collab</string>
<key>SchemeName</key><string>Collab</string>
<key>CreationDate</key><date>$(date -u '+%Y-%m-%dT%H:%M:%SZ')</date>
<key>ApplicationProperties</key><dict>
<key>ApplicationPath</key><string>Applications/Collab.app</string>
<key>Architectures</key><array><string>arm64</string><string>x86_64</string></array>
<key>CFBundleIdentifier</key><string>org.collabcore.setup</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>IconPaths</key><array><string>Applications/Collab.app/Contents/Resources/Collab.icns</string></array>
</dict></dict></plist>
EOF
plutil -lint "$archive/Info.plist"
