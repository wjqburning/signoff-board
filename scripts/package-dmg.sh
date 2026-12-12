#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
app="dist/Signoff Board.app"
tag=${1:?Usage: scripts/package-dmg.sh vX.Y.Z}
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
if [[ ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ || "$tag" != "v$version" ]]; then
  echo "Expected tag v$version for this app, got $tag" >&2
  exit 1
fi

stage=$(mktemp -d "dist/dmg.XXXXXX")
trap 'rm -rf "$stage"' EXIT
chmod 755 "$stage"
bundle="$stage/Signoff Board.app"
ditto "$app" "$bundle"
codesign --verify --deep --strict "$bundle"
for binary in signoff-board signoff-mcp; do
  lipo -verify_arch arm64 "$bundle/Contents/MacOS/$binary"
done
ln -s /Applications "$stage/Applications"

image="dist/Signoff-Board-$tag-macos-arm64.dmg"
hdiutil create -volname "Signoff Board" -srcfolder "$stage" -fs HFS+ -format UDZO "$image"
hdiutil verify "$image"
