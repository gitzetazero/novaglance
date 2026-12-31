#!/bin/sh
# Installs NovaGlance for all users of this computer, or removes it:
#   sudo ./install.sh
#   sudo ./install.sh --remove
set -eu
cd "$(dirname "$0")"

if [ "$(id -u)" != 0 ]; then
    echo "Run this with sudo: the dongle needs a system rule." >&2
    exit 1
fi

program=/usr/local/bin/novaglance
entry=/usr/local/share/applications/novaglance.desktop
icon=/usr/local/share/icons/hicolor/scalable/apps/novaglance.svg
rule=/etc/udev/rules.d/70-novaglance.rules

if [ "${1:-}" = --remove ]; then
    rm -f "$program" "$entry" "$icon" "$rule"
    echo "NovaGlance was removed."
    exit
fi

install -Dm755 novaglance "$program"
install -Dm644 novaglance.desktop "$entry"
install -Dm644 novaglance.svg "$icon"
install -Dm644 70-novaglance.rules "$rule"
udevadm control --reload
udevadm trigger --subsystem-match=hidraw --action=add
echo "Done. Start NovaGlance from your applications."
