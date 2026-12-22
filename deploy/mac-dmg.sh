#!/bin/sh
# sh deploy/mac-dmg.sh RELEASE_DIRECTORY [NOTARIZED_APP]
set -eu
d=$1
v=v0.8.0
stage=$(mktemp -d)
if [ "$#" -eq 2 ]; then
  app="$stage/image/Collab.app"
  mkdir "$stage/image"
  ditto "$2" "$app"
  codesign --verify --strict --deep "$app"
  xcrun stapler validate "$app"
  spctl --assess --type execute "$app"
  test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "${v#v}"
else
  lipo -create "$d/collab-$v-macos-arm64" "$d/collab-$v-macos-x86_64" -output "$stage/universal"
  sh deploy/mac-app.sh "$stage/universal" "$stage/image"
fi
# Notification Center uses the sending app's bundle identity and icon.
app="$stage/image/Collab.app"
test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = org.collabcore.setup
test "$(plutil -extract CFBundleIconFile raw "$app/Contents/Info.plist")" = Collab
test -s "$app/Contents/Resources/Collab.icns"
ln -s /Applications "$stage/image/Applications"
hdiutil create -quiet -volname Collab -format UDZO -srcfolder "$stage/image" "$d/Collab-$v.dmg"
hdiutil verify -quiet "$d/Collab-$v.dmg"
