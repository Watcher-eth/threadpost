#!/bin/sh
# sh deploy/mac-dmg.sh RELEASE_DIRECTORY
set -eu
d=$1
v=v0.8.0
stage=$(mktemp -d)
lipo -create "$d/collab-$v-macos-arm64" "$d/collab-$v-macos-x86_64" -output "$stage/universal"
sh deploy/mac-app.sh "$stage/universal" "$stage/image"
ln -s /Applications "$stage/image/Applications"
hdiutil create -quiet -volname Collab -format UDZO -srcfolder "$stage/image" "$d/Collab-$v.dmg"
hdiutil verify -quiet "$d/Collab-$v.dmg"
