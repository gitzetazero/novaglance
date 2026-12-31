#!/bin/sh
# Makes dist/NovaGlance-macOS.zip with the app inside.
#   unix/macos/package.sh <program> <version>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
app=$root/dist/NovaGlance.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m755 "$1" "$app/Contents/MacOS/novaglance"
sed "s/VERSION/$2/" "$here/Info.plist" > "$app/Contents/Info.plist"
cp "$root/LICENSE" "$app/Contents/Resources/"

icons=$(mktemp -d)/novaglance.iconset
mkdir "$icons"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        name=icon_${size}x${size}
        [ $scale = 1 ] || name=$name@2x
        sips -s format png -z $((size * scale)) $((size * scale)) \
            "$root/docs/logo.svg" --out "$icons/$name.png" > /dev/null
    done
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/novaglance.icns"

# Signed without a certificate: Macs with Apple chips run nothing unsigned.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "$root/dist/NovaGlance-macOS.zip"
