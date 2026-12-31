<p align="center"><img src="docs/logo.svg" width="112" alt=""></p>

<h1 align="center">NovaGlance</h1>

A tiny Windows tray app for the SteelSeries Arctis Nova 5. See the battery,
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
- **40 languages.** It starts in the language of Windows. Change it with the gear
  button.
- **Measured battery life:** how long a full charge lasts, worked out from the
  drain the app has watched. The headset reports no battery health, so the app
  does not show one.

![The popups](docs/popups.png)

## Install

Download `NovaGlance-Setup.exe` from the
[latest release](https://github.com/gitzetazero/novaglance/releases/latest) and
open it. It needs no administrator rights. The file is not signed, so Windows
may warn you before it opens.

![The setup wizard](docs/setup.png)

The wizard asks for your language, your headset and whether to start with
Windows. You can change the language and the start with Windows later, with the
gear button. Remove the app under *Installed apps* in
Windows' settings.

Windows 11 may hide the icon at first. Click the arrow next to the clock and
drag the headset out.

To quit, right-click the icon. While the headset is off there is no icon; start
the program again to open the panel, which then has a Quit button.

## Charging

A Nova 5 that is switched on does not say when it is charging: it keeps
reporting "on battery". NovaGlance goes by the level instead, and says
"charging" once it has climbed by 2%. That takes a few minutes, and so does
noticing that you unplugged it.

## Resource use

Measured on one Windows 11 PC, release build:

| | CPU | Private memory | GPU |
|---|---|---|---|
| In the tray | 0.002% of one core | 1.5 MB, about 3 MB once the panel has been open | None |

It is one thread that sleeps between checks, one every 10 seconds. Without the
dongle it does not check at all. The panel and popups exist only while open, and
animations follow Windows' "Animation effects" setting.

## Games and anti-cheat

Popups are ordinary always-on-top windows. NovaGlance does not inject, hook or
read other programs. No anti-cheat vendor has reviewed it.

They show over borderless games. A game in true exclusive fullscreen can hide
them, so the sounds are there as a backup.

## Privacy

No network access, and the app never opens the microphone. It stores the battery
life measurement and your language, in the registry under
`HKEY_CURRENT_USER\Software\NovaGlance`.

## Languages

The texts are in [lang](lang), one file per language. They have not been checked
by native speakers yet, so corrections are welcome. A missing phrase stops the
build, and a test checks that every text fits.

## Development

You need [Rust](https://rustup.rs) on Windows.

```
cargo build --release                                      # the app alone
cargo run --manifest-path setup/Cargo.toml --bin pack      # dist/NovaGlance-Setup.exe
cargo test
cargo test --manifest-path setup/Cargo.toml
cargo clippy --release -- -D warnings
cargo test plays_on_this_pc -- --ignored   # plays every sound
```

GitHub tests every change. To publish a version, set it in `Cargo.toml` and
`setup/Cargo.toml`, run `cargo test` in both folders so that the lock files
follow, commit, and push a tag:

```
git tag v0.1.2
git push origin main v0.1.2
```

GitHub then builds the installer and adds it to a new release.

The USB protocol and design notes are in
[docs/superpowers/specs](docs/superpowers/specs/2026-12-31-novaglance-design.md).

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
