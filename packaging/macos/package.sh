#!/bin/sh
# Builds Kernal Studio and packs it into
# target/package/kernal-studio-<version>-macos-<arch>.dmg, for the architecture
# of this Mac.
#
#   packaging/macos/package.sh [--docs DIR]
#
# --docs: folder of documentation packs (.ksdoc) to include. Without it, they can
# be downloaded from the Settings of the IDE.
#
# The application has an "ad hoc" signature, without which it would not start on
# Apple Silicon. It is not notarized: macOS asks for a confirmation in
# System Settings > Privacy & Security at the first start.
set -eu

docs_src=
case "${1:-}" in
    "") ;;
    --docs)
        [ $# -eq 2 ] || { echo "--docs expects a folder." >&2; exit 2; }
        docs_src=$(cd "$2" && pwd)
        ;;
    *) echo "Usage: $0 [--docs DIR]" >&2; exit 2 ;;
esac

packaging_dir=$(cd "$(dirname "$0")" && pwd)
cd "$packaging_dir/../.."

MACOSX_DEPLOYMENT_TARGET=11.0
export MACOSX_DEPLOYMENT_TARGET
cargo build --release --locked -p c64-ide
version=$(cargo pkgid --locked -p c64-ide | sed 's/.*[#@]//')

name="kernal-studio-$version-macos-$(uname -m)"
stage="target/package/$name"
app="$stage/Kernal Studio.app"
rm -rf "$stage"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/c64-ide "$app/Contents/MacOS/kernal-studio"
cp "$packaging_dir/kernal-studio.icns" "$app/Contents/Resources/"
cp -R assets/licenses "$app/Contents/Resources/"
python3 packaging/notices.py "$app/Contents/Resources/licenses"
sed -e "s/@VERSION@/$version/" -e "s/@MINIMUM@/$MACOSX_DEPLOYMENT_TARGET/" \
    "$packaging_dir/Info.plist" >"$app/Contents/Info.plist"
if [ -n "$docs_src" ]; then
    mkdir "$app/Contents/Resources/doc"
    cp "$docs_src"/*.ksdoc "$app/Contents/Resources/doc/"
fi

plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"

# The window of the disk image offers to drag the application there.
ln -s /Applications "$stage/Applications"
hdiutil create -volname "Kernal Studio" -srcfolder "$stage" -ov -format UDZO \
    "target/package/$name.dmg"
echo "Package: target/package/$name.dmg"
