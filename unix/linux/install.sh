#!/bin/sh
# Installs NovaGlance for you, on any distribution, or removes it:
#   ./install.sh
#   ./install.sh --remove
#
# The program goes into your home folder, so this also works where the system
# itself is read-only, as on SteamOS. Only the rule that lets you use the USB
# dongle needs your password.
set -eu
cd "$(dirname "$0")"

data=${XDG_DATA_HOME:-$HOME/.local/share}
program=$HOME/.local/bin/novaglance
entry=$data/applications/novaglance.desktop
icon=$data/icons/hicolor/scalable/apps/novaglance.svg
login=${XDG_CONFIG_HOME:-$HOME/.config}/autostart/novaglance.desktop
rule=/etc/udev/rules.d/70-novaglance.rules
# SteamOS forgets changes to /etc in an update, except what is listed here.
keep=/etc/atomic-update.conf.d

if [ "$(id -u)" = 0 ]; then
    if [ -n "${SUDO_USER:-}" ]; then
        echo "Run this without sudo. It asks for your password when needed." >&2
        exit 1
    fi
    as_root() { "$@"; }
else
    as_root() { sudo "$@"; }
fi

if [ "${1:-}" = --remove ]; then
    rm -f "$program" "$entry" "$icon" "$login"
    as_root rm -f "$rule" "$keep/novaglance.conf"
    echo "NovaGlance was removed."
    exit
fi

install -Dm755 novaglance "$program"
install -Dm644 novaglance.svg "$icon"
mkdir -p "$(dirname "$entry")"
# Not every desktop looks for programs in the home folder.
sed "s|^Exec=.*|Exec=\"$program\"|" novaglance.desktop > "$entry"

echo "The rule for the USB dongle needs your password."
as_root install -Dm644 70-novaglance.rules "$rule"
if [ -d "$keep" ]; then
    echo "$rule" | as_root tee "$keep/novaglance.conf" > /dev/null
fi
if [ -d /run/udev ]; then
    as_root udevadm control --reload
    as_root udevadm trigger --subsystem-match=hidraw --action=add
fi
echo "Done. Start NovaGlance from your applications."
