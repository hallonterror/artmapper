#!/bin/sh
# Builds dist/ArtMapper.app: the release build, the icon and the .artmap
# file type. With --install, also replaces /Applications/ArtMapper.app.
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
APP=dist/ArtMapper.app

cargo build --release

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/artmapper "$APP/Contents/MacOS/"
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

# A local ("ad hoc") signature: enough to run on this Mac.
codesign --force --sign - "$APP"
echo "Built $APP ($VERSION)"

if [ "${1:-}" = "--install" ]; then
    rm -rf /Applications/ArtMapper.app
    cp -R "$APP" /Applications/
    # Tell Launch Services about the app and its file type right away.
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
        -f /Applications/ArtMapper.app
    echo "Installed /Applications/ArtMapper.app"
fi
