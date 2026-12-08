#!/bin/sh
# Builds dist/ArtMapper.app: the release build, the icon and the .artmap
# file type.
#   --install    also replaces /Applications/ArtMapper.app
#   --universal  one app for both Apple Silicon and Intel Macs (needs
#                `rustup target add aarch64-apple-darwin x86_64-apple-darwin`)
#   --dmg        also packs the app into dist/ArtMapper-<version>-macos.dmg
set -eu
cd "$(dirname "$0")/.."

INSTALL=no
UNIVERSAL=no
DMG=no
for arg in "$@"; do
    case "$arg" in
        --install) INSTALL=yes ;;
        --universal) UNIVERSAL=yes ;;
        --dmg) DMG=yes ;;
        *) echo "Unknown option: $arg" >&2; exit 2 ;;
    esac
done

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
APP=dist/ArtMapper.app

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
if [ "$UNIVERSAL" = yes ]; then
    cargo build --release --target aarch64-apple-darwin
    cargo build --release --target x86_64-apple-darwin
    lipo -create -output "$APP/Contents/MacOS/artmapper" \
        target/aarch64-apple-darwin/release/artmapper \
        target/x86_64-apple-darwin/release/artmapper
else
    cargo build --release
    cp target/release/artmapper "$APP/Contents/MacOS/"
fi
sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"

# Icon: every size macOS asks for, from the 1024 px picture.
ICONSET=$(mktemp -d)/AppIcon.iconset
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
    sips -z $size $size packaging/macos/icon.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double packaging/macos/icon.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$ICONSET")"

# A local ("ad hoc") signature: enough to run on this Mac. A downloaded
# copy needs "Open Anyway" in System Settings → Privacy & Security once.
codesign --force --sign - "$APP"
echo "Built $APP ($VERSION)"

if [ "$DMG" = yes ]; then
    # The app next to a link to /Applications, to drag it onto.
    STAGE=$(mktemp -d)
    cp -R "$APP" "$STAGE/"
    ln -s /Applications "$STAGE/Applications"
    IMAGE="dist/ArtMapper-$VERSION-macos.dmg"
    rm -f "$IMAGE"
    hdiutil create -quiet -volname ArtMapper -srcfolder "$STAGE" -format UDZO "$IMAGE"
    rm -rf "$STAGE"
    echo "Built $IMAGE"
fi

if [ "$INSTALL" = yes ]; then
    rm -rf /Applications/ArtMapper.app
    cp -R "$APP" /Applications/
    # Tell Launch Services about the app and its file type right away.
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
        -f /Applications/ArtMapper.app
    echo "Installed /Applications/ArtMapper.app"
fi
