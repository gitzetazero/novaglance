<p align="center"><img src="docs/logo.svg" width="112" alt=""></p>

<h1 align="center">NovaGlance</h1>

A tiny tray app for the SteelSeries Arctis Nova 5, on Windows, Linux and macOS.
See the battery,
change the headset's settings, and get told when to charge it, without
SteelSeries GG.

![The panel in dark and light, and the options](docs/panel.png)

## Supported headsets

| Arctis Nova model | Supported | USB ID |
|---|---|---|
| **Arctis Nova 5** | Yes, tested on a real one | `1038:2232` |
| **Arctis Nova 5X** | Recognised, but not tested | `1038:2253`, `1038:2264` |
| All others: Nova 1, 3, 4, 7, Pro and their variants | No | |

The other models use different commands, so NovaGlance ignores them. The
wireless dongle must be plugged in; the app cannot see the headset over
Bluetooth.

## What it does

- **Battery in the tray**, as a number inside a small headset. The icon is there
  only while the headset is connected.
- **Settings:** mic volume, sidetone, idle turn-off, mute light, wireless mode
  and volume limiter. Click the icon to open the panel.
- **Popups with their own sounds:** low battery (20%), charging started or
  stopped, 80% reached, fully charged, and headset connected or disconnected.
- **A sound for every option.** Range, Speed, each light level and each slider
  step all sound different.
- **Tells you about new versions.** It looks once a day, which you can switch off,
  or whenever you pick *Check for updates*. It never downloads or installs
  anything by itself: it opens the release page.
- **40 languages.** It starts in the language of your system, and you can change
  it at any time.
- **Measured battery life:** how long a full charge lasts, worked out from the
  drain the app has watched. The headset reports no battery health, so the app
  does not show one.

![The popups](docs/popups.png)

**Careful with sidetone:** with the mic pushed in and the volume wheel up, your
voice can feed back into a loud howl. Pull the mic out and turn the wheel down
first. NovaGlance goes only up to 5 of 10 and reminds you when you switch it on.

If you change a setting and the headset does not react, change sidetone once in
SteelSeries' Arctis Companion phone app. On our headset that made it obey the PC
again; why it had stopped is not known.

On Linux and macOS there is no panel: the same settings are in the menu of the
tray icon, and the popups use the system's own style on Linux.

## Install

Everything is in the
[latest release](https://github.com/gitzetazero/novaglance/releases/latest).
None of the files are signed with a paid certificate, so Windows and macOS may
warn you before they open.

### Windows

Open `NovaGlance-Setup.exe`. It needs no administrator rights.

![The setup wizard](docs/setup.png)

The wizard asks for your language, your headset and whether to start with
Windows. You can change the language and the start with Windows later, with the
gear button. Remove the app under *Installed apps* in Windows' settings.

Windows 11 may hide the icon at first. Click the arrow next to the clock and
drag the headset out.

To quit, right-click the icon. While the headset is off there is no icon; start
the program again to open the panel, which then has a Quit button.

### Linux

For 64-bit PCs. Download the file for your distribution, then run the command in
the folder it is in:

| Distribution | Command |
|---|---|
| **Arch**, **CachyOS**, **Manjaro**, EndeavourOS, Omarchy | `sudo pacman -U novaglance-x86_64.pkg.tar.zst` |
| **Ubuntu**, **Debian**, **Linux Mint**, MX Linux, Pop!_OS, Zorin OS, AnduinOS, PikaOS | `sudo apt install ./novaglance_amd64.deb` |
| **Fedora**, Nobara | `sudo dnf install ./novaglance-x86_64.rpm` |
| **openSUSE** | `sudo zypper install --allow-unsigned-rpm ./novaglance-x86_64.rpm` |
| SteamOS, **Bazzite** and any other | Unpack `novaglance-linux-x86_64.tar.gz` and run `./install.sh` in its folder |

GitHub installs the package on each distribution in **bold**, runs it there with a
pretend USB headset, and removes it again, before every release. The others are
built from one of those and use the same package, but have not been tried.
SteamOS cannot be run there either; its read-only system is imitated on Arch.

`install.sh` puts the program in your home folder and asks for your password only
for the rule that lets you use the dongle. On a Steam Deck, first set a password
with `passwd` in desktop mode. `./install.sh --remove` removes it again.

GNOME shows tray icons only with the
[AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/),
which Ubuntu already has. The sounds need `pw-play`, `paplay` or `aplay`, and
looking for updates needs `curl` or `wget`; most systems have them. NixOS needs its own kind of package, which does not exist yet.

### macOS

Needs macOS 11 or later, on Apple or Intel chips. Unzip
`NovaGlance-macOS.zip` and move NovaGlance to Applications. The first time,
macOS blocks it; allow it under *System Settings › Privacy & Security*.

### On both

Starting at login is off until you switch it on in the menu. While the headset
is off there is no icon, so to quit then, run `pkill novaglance`.

**These two versions have not been tried with a real headset yet.** GitHub tests
them on every change: on Linux with a pretend USB headset, on macOS only with a
pretend one inside the program. Please
[report](https://github.com/gitzetazero/novaglance/issues) how it goes.

## Charging

A Nova 5 that is switched on does not say when it is charging: it keeps
reporting "on battery". NovaGlance goes by the level instead, and says
"charging" once it has climbed by 2%. That takes a few minutes, and so does
noticing that you unplugged it.

## Resource use

Measured on one Windows 11 PC, release build:

| | CPU | Private memory | GPU |
|---|---|---|---|
| In the tray | 0.002% of one core | 1.5 MB, up to 2.3 MB once the panel has been open | None |

On Linux, a run of 30 seconds in the tray took no measurable CPU time and 2 MB of
memory. On macOS it took about 45 MB, which counts the system libraries it uses.

On Windows it is one thread that sleeps between checks, one every 10 seconds. Without the
dongle it does not check at all. The panel and popups exist only while open, and
animations follow Windows' "Animation effects" setting.

## Games and anti-cheat

Popups are ordinary always-on-top windows. NovaGlance does not inject, hook or
read other programs. No anti-cheat vendor has reviewed it.

They show over borderless games. A game in true exclusive fullscreen can hide
them, so the sounds are there as a backup.

## Privacy

The app never opens the microphone. It goes online for one thing: once a day it asks
GitHub for the address of the newest release. It sends nothing about you or your
headset, but as with any website, GitHub sees your IP address. You can switch this
off in the options, or in the tray menu on Linux and macOS.

It stores the battery life measurement, your language and your choice about updates: on Windows in the registry under
`HKEY_CURRENT_USER\Software\NovaGlance`, on Linux in `~/.config/novaglance`, and
on macOS in `~/Library/Application Support/NovaGlance`.

## Languages

The texts are in [lang](lang), one file per language. They have not been checked
by native speakers yet, so corrections are welcome. A missing phrase stops the
build, and a test checks that every text fits.

## Development

You need [Rust](https://rustup.rs). The Windows app is in `src`, its wizard in
`setup`, and the program for Linux and macOS in `unix`.

```
cargo build --release                                      # the app alone
cargo run --manifest-path setup/Cargo.toml --bin pack      # dist/NovaGlance-Setup.exe
cargo test
cargo test --manifest-path setup/Cargo.toml
cargo test --manifest-path unix/Cargo.toml
cargo clippy --release -- -D warnings
cargo test plays_on_this_pc -- --ignored   # plays every sound
```

GitHub tests every change. To publish a version, set it in `Cargo.toml`,
`setup/Cargo.toml` and `unix/Cargo.toml`, run `cargo test` in all three folders so
that the lock files follow, commit, and push a tag:

```
git tag v0.4.1
git push origin main v0.4.1
```

GitHub then builds everything and adds it to a new release.

The USB protocol is described in [docs/protocol.md](docs/protocol.md).

## Credits

The USB commands were documented by
[HeadsetControl](https://github.com/Sapd/HeadsetControl) and
[Linux Arctis Manager](https://github.com/elegos/Linux-Arctis-Manager). No code
was copied from either.

## License

The code is licensed under [MIT](LICENSE).

**The photo of the headset is the property of SteelSeries and is not covered by
that license.** This applies to the files in [assets](assets/README.md) and to
the photo in the screenshots. It is used only to show which headset the app
works with. SteelSeries and Arctis are trademarks of their owner. NovaGlance is
an independent project, not affiliated with or endorsed by SteelSeries.
