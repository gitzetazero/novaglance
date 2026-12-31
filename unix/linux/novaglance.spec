# For Fedora and openSUSE. package.sh passes the version and the folder with
# the finished files.
%global debug_package %{nil}
%global __os_install_post %{nil}

Name:           novaglance
Version:        %{version}
Release:        1
Summary:        Arctis Nova 5 battery and settings in the tray
License:        MIT
URL:            https://github.com/gitzetazero/novaglance
BuildArch:      x86_64
Recommends:     (pipewire-utils or pipewire-tools or pulseaudio-utils or alsa-utils)
Recommends:     (gnome-shell-extension-appindicator if gnome-shell)

%description
Shows the headset's battery, changes its settings and tells you when to charge
it. Not affiliated with SteelSeries.

%install
install -Dm755 %{ready}/novaglance %{buildroot}/usr/bin/novaglance
install -Dm644 %{ready}/novaglance.desktop %{buildroot}/usr/share/applications/novaglance.desktop
install -Dm644 %{ready}/novaglance.svg %{buildroot}/usr/share/icons/hicolor/scalable/apps/novaglance.svg
install -Dm644 %{ready}/70-novaglance.rules %{buildroot}/usr/lib/udev/rules.d/70-novaglance.rules
install -Dm644 %{ready}/LICENSE %{buildroot}/usr/share/licenses/novaglance/LICENSE

%post
if [ -d /run/udev ]; then
    udevadm control --reload || :
    udevadm trigger --subsystem-match=hidraw --action=add || :
fi

%files
/usr/bin/novaglance
/usr/share/applications/novaglance.desktop
/usr/share/icons/hicolor/scalable/apps/novaglance.svg
/usr/lib/udev/rules.d/70-novaglance.rules
/usr/share/licenses/novaglance
