#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

case "${1:-installer}" in
    app) profile=debug ;;
    installer) profile=release ;;
    *) echo "Usage: $0 [app|installer]" >&2; exit 2 ;;
esac

version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract LSMinimumSystemVersion raw packaging/Info.plist)
export MACOSX_DEPLOYMENT_TARGET
if [[ $profile == release ]]; then
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~"
    cargo build --locked --release --target-dir target
else
    cargo build --locked --target-dir target
fi

stage=$(mktemp -d target/package.XXXXXXXX)
trap 'rm -rf "$stage"' EXIT
app="$stage/payload/Cleanup.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/$profile/cleanup" "$app/Contents/MacOS/"
strip -x "$app/Contents/MacOS/cleanup"
cp packaging/Info.plist "$app/Contents/"
plutil -insert CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
cp packaging/Cleanup.icns "$app/Contents/Resources/"
cp -R packaging/*.lproj "$app/Contents/Resources/"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"
codesign --force --sign - "$app"
codesign --verify --strict "$app"

if [[ $profile == debug ]]; then
    rm -rf target/Cleanup.app
    mv "$app" target/Cleanup.app
    exit 0
fi

arch=$(lipo -archs "$app/Contents/MacOS/cleanup")
image="Cleanup-$version-$arch.dmg"
ln -s /Applications "$stage/payload/Applications"
hdiutil create -volname Cleanup -fs HFS+ -format UDZO \
    -srcfolder "$stage/payload" "$stage/$image"
hdiutil verify "$stage/$image"
mkdir -p dist
mv "$stage/$image" "dist/$image"
echo "dist/$image"
