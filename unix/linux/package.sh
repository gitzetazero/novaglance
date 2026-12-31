#!/bin/sh
# Makes dist/novaglance-linux-x86_64.tar.gz and dist/novaglance_amd64.deb.
#   unix/linux/package.sh <program> <version>
set -eu
program=$(realpath "$1")
version=$2
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$root/dist"

folder=$work/novaglance
mkdir "$folder"
install -m755 "$program" "$folder/novaglance"
install -m755 "$here/install.sh" "$folder"
install -m644 "$here/novaglance.desktop" "$here/70-novaglance.rules" "$root/LICENSE" "$folder"
install -m644 "$root/docs/logo.svg" "$folder/novaglance.svg"
tar -C "$work" --owner=0 --group=0 -czf "$root/dist/novaglance-linux-x86_64.tar.gz" novaglance

deb=$work/deb
install -Dm755 "$program" "$deb/usr/bin/novaglance"
install -Dm644 "$here/novaglance.desktop" "$deb/usr/share/applications/novaglance.desktop"
install -Dm644 "$root/docs/logo.svg" "$deb/usr/share/icons/hicolor/scalable/apps/novaglance.svg"
install -Dm644 "$here/70-novaglance.rules" "$deb/usr/lib/udev/rules.d/70-novaglance.rules"
install -Dm644 "$root/LICENSE" "$deb/usr/share/doc/novaglance/copyright"
mkdir "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<END
Package: novaglance
Version: $version
Architecture: amd64
Maintainer: gitzetazero <218165842+gitzetazero@users.noreply.github.com>
Section: utils
Priority: optional
Recommends: pipewire-bin | pulseaudio-utils | alsa-utils
Homepage: https://github.com/gitzetazero/novaglance
Description: Arctis Nova 5 battery and settings in the tray
 Shows the headset's battery, changes its settings and tells you when to
 charge it. Not affiliated with SteelSeries.
END
cat > "$deb/DEBIAN/postinst" <<'END'
#!/bin/sh
set -e
if [ "$1" = configure ] && [ -d /run/udev ]; then
    udevadm control --reload || true
    udevadm trigger --subsystem-match=hidraw --action=add || true
fi
END
chmod 755 "$deb/DEBIAN/postinst"
dpkg-deb --root-owner-group --build "$deb" "$root/dist/novaglance_amd64.deb"
