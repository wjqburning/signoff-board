#!/bin/sh
set -eu

if [ "$(uname -s)" != Darwin ]; then
    printf '%s\n' 'Build the macOS bundle on a Mac.' >&2
    exit 1
fi

profile=release
target=release
case "${1:-}" in
    "") ;;
    --debug) profile=dev; target=debug ;;
    *) printf '%s\n' 'Usage: scripts/bundle-macos.sh [--debug]' >&2; exit 2 ;;
esac

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
version=$(awk -F '"' '$1 == "version = " { print $2; exit }' Cargo.toml)
target_dir=$(mktemp -d "${TMPDIR:-/tmp}/signoff-bundle.XXXXXX")
trap 'rm -rf "$target_dir"' EXIT
# Keep Cargo's normal build cache; only the bundle staging directory is temporary.
cargo build --locked --profile "$profile" --bins
cargo_target=$(cargo metadata --locked --no-deps --format-version=1 |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')
app="$target_dir/Signoff Board.app"
mkdir -p "$app/Contents/MacOS" "$root/dist"
install -m 0755 "$cargo_target/$target/signoff-board" "$app/Contents/MacOS/signoff-board"
install -m 0755 "$cargo_target/$target/signoff-mcp" "$app/Contents/MacOS/signoff-mcp"
sed "s/@VERSION@/$version/g" assets/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app/Contents/MacOS/signoff-mcp"
codesign --force --sign - "$app"
destination="$root/dist/Signoff Board.app"
if [ -e "$destination" ]; then
    # Replace only the bundle generated in dist, after the new bundle is complete.
    rm -rf "$destination"
fi
ditto "$app" "$destination"
printf '%s\n' "$destination"
