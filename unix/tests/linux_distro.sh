#!/bin/sh
# Installs the right package on this distribution, runs the program with a
# pretend USB headset, and removes it again. Meant for a throwaway container:
#   docker run --rm --privileged -v /dev:/dev -v "$PWD:/work" -w /work \
#       archlinux unix/tests/linux_distro.sh [home]
#
# "home" uses install.sh instead, with /usr read-only as on SteamOS.
set -eu
. /etc/os-release
echo "== $PRETTY_NAME"
kind=${1:-package}

run() {
    dbus-run-session -- /usr/bin/python3 unix/tests/linux_desktop.py "$1"
}

export DEBIAN_FRONTEND=noninteractive
case " $ID ${ID_LIKE:-} " in
*" arch "*)
    pacman -Syu --noconfirm --needed dbus python-dbus python-gobject > /dev/null
    add() { pacman -U --noconfirm dist/novaglance-x86_64.pkg.tar.zst; }
    remove() { pacman -R --noconfirm novaglance-bin; }
    ;;
*" debian "* | *" ubuntu "*)
    apt-get update -qq
    apt-get install -y -qq dbus python3-dbus python3-gi > /dev/null
    add() { apt-get install -y --no-install-recommends ./dist/novaglance_amd64.deb; }
    remove() { apt-get remove -y novaglance; }
    ;;
*" suse "* | *" opensuse "*)
    zypper -q -n install dbus-1-daemon python3 python3-dbus-python python3-gobject > /dev/null
    add() { zypper -n install --allow-unsigned-rpm ./dist/novaglance-x86_64.rpm; }
    remove() { zypper -n remove novaglance; }
    ;;
*" fedora "*)
    # Systems made from an image, such as Bazzite, have these already or not.
    dnf -q -y install dbus-daemon python3-dbus python3-gobject > /dev/null
    add() { dnf -y install ./dist/novaglance-x86_64.rpm; }
    remove() { dnf -y remove novaglance; }
    ;;
*)
    echo "unknown distribution" >&2
    exit 1
    ;;
esac

if [ "$kind" = home ]; then
    mount --bind /usr /usr
    mount -o remount,bind,ro /usr
    if touch /usr/test 2> /dev/null; then
        echo "/usr is not read-only" >&2
        exit 1
    fi
    export HOME=/tmp/home
    mkdir -p "$HOME" /etc/atomic-update.conf.d
    tar -xzf dist/novaglance-linux-x86_64.tar.gz -C /tmp
    /tmp/novaglance/install.sh
    grep -q "$HOME/.local/bin/novaglance" "$HOME/.local/share/applications/novaglance.desktop"
    grep -q 70-novaglance.rules /etc/atomic-update.conf.d/novaglance.conf
    run "$HOME/.local/bin/novaglance"
    /tmp/novaglance/install.sh --remove
    test ! -e "$HOME/.local/bin/novaglance"
    test ! -e /etc/udev/rules.d/70-novaglance.rules
else
    add
    test -e /usr/lib/udev/rules.d/70-novaglance.rules
    run /usr/bin/novaglance
    remove
    test ! -e /usr/bin/novaglance
fi
echo "== $PRETTY_NAME works ($kind)"
