# NovaGlance design

Status: approved in chat on 2026-12-31 ("Yes, build it, with Material UI design").
Name: NovaGlance (package and binary `novaglance`).

## Intent

See the SteelSeries Arctis Nova 5's battery, and everything else it reports,
without running SteelSeries GG. The why is our reading; the user did not
correct it.

## What the user approved

- Tray icon showing the battery number. Color changes when low or charging.
  Hover text such as `Nova 5: 25%, on battery`.
- Clicking the icon opens a details window. Right-click offers Refresh and Quit.
- Refresh every 30 seconds.
- One Windows notification when the battery drops to 20%.
- Headset off or dongle unplugged: say so, never show an old number, recover
  without a restart.
- View only: never change a headset setting.
- Leave out values we cannot confirm. ChatMix and Bluetooth need a test with
  the user first.
- Windows first, one `.exe`, no network access, MIT license.
- Nova 5X is listed as untested.
- Material Design look.

### Changes the user made during the build

These replace the points above where they differ.

- Uses the minimum PC resources possible.
- A logo that shows the headset model and its battery.
- Tray only: no regular window. The details are a panel above the tray.
- No equalizer. All other settings can be changed, not just viewed.
- The tray icon exists only while the headset is connected. Losing it shows a
  popup, also over full-screen programs.
- The battery number must be in the icon.
- Popups with own sounds for charging started, charging stopped, 80% (advises
  unplugging) and full. Own sounds for connect and disconnect too.
- Animations everywhere.
- Battery health only if it is real data.
- A low-battery popup in the same way. Nothing may upset game anti-cheats.
- Well translated into every language the headset is sold in. The language can
  be switched in the panel.
- A popup for connecting too.
- Charging must be noticed while the headset is switched on.
- A setup wizard with a choice of language. It may use any resources.
- Start with Windows: on by default in the wizard, a switch in the panel.
- A sound of its own for every option.
- The real white headset pictured in the panel. Published with a clear notice
  that the photo belongs to SteelSeries.
- No microphone mute status: it can only be seen by keeping the microphone open,
  which the user does not want.

## Approaches

1. **Tray icon plus window (picked).** Battery is always visible.
2. Plain window: simpler, but has to be opened to be useful.
3. Terminal command: good for scripts, no glanceable battery.

## Our calls

- **Rust calling Windows directly.** No UI toolkit, no standard library in the
  shipped program, `windows-sys` declarations as the only dependency. Another
  language would make the same Windows calls, so it would not use less.
- **One thread that sleeps** until Windows or the headset wakes it.
- **The panel and popups exist only while open.** Closing one frees it.
- **Closed panel: ask only for the battery.** Settings are read on opening.
- **A check every 10 seconds**, so a disconnect is noticed quickly. Measured at
  about half a millisecond each. Without a dongle there are no checks; Windows
  says when one is plugged in. Interface 5 is listened to as well, in case the
  headset announces changes; we have not seen it do so.
- **Three misses before "disconnected"**, so one lost reply or the PC waking up
  does not raise a false alarm.
- **Popups are ordinary windows**: topmost, never focused, click-through. No
  injection, hooks or overlays inside games. A game in true exclusive
  fullscreen can hide them, so low battery also has
  a sound.
- **Own sounds**, computed by the app, for connect, disconnect and low battery;
  the user did not want Windows' own. The dongle stays an output while the
  headset is off, so the disconnect sound goes to all other outputs instead.
- **Hand-drawn digits below 20 pixels**, where font text blurs. The tray icon is
  not animated: that would keep waking the processor.
- **Animations run on a timer that exists only while something moves**, and
  follow Windows' "Animation effects" setting.
- **Charging is worked out from the level.** Recorded from a real headset, the
  power byte stays at 3 while charging and only the level climbs, by 1 to 7
  percent every two minutes. A rise of 2 above the lowest level since connecting
  counts as charging. It ends after 3 readings in a row below the peak, or after
  20 minutes without a rise below 95%.
- **40 languages** in `lang/*.txt`, checked at build time. Arabic and Hebrew
  mirror the panel. Text shrinks to fit, and a test keeps it above 80%.
- **The wizard is its own program** that carries the app inside. It installs for
  the current user only and removes only what it installed.
- **The photo is optional**: without its files the build draws a headset.
- **No battery health.** The headset reports none. Instead the app measures time
  per percent while watching the battery drain, and needs 20% before it says
  anything. Gaps, such as sleep or the headset being off, are not counted.
- **80% is not announced when charging starts above it.** Full means 100%.
- **Without an icon there is no menu**, so starting the app again opens the
  panel, which then has a Quit button.
- **Material Design 3** drawn by us: own anti-aliased shapes, Windows (GDI) for
  text. No graphics driver is loaded. Follows the Windows light/dark setting.
- Low is 20% or less. The notification re-arms on charging or above 25%, so a
  reading that wobbles around 20% does not repeat it.

## Protocol

USB `1038:2232` (Nova 5) and `1038:2253` / `1038:2264` (Nova 5X), usage page
`0xFFC0`, usage `1`. Requests are 65 bytes: `00`, the command, then zeros.
Offsets below count from the command byte of the reply. All were read from a
real Nova 5 on 2026-12-31.

| Command | Offset | Meaning |
|---|---|---|
| `B0` | 1 | Radio: 0 and 1 not paired, 2 paired but off, 3 connected |
| `B0` | 3 | Battery percent |
| `B0` | 4 | 1 charging, 2 plugged in and not charging, 3 on battery |
| `20` | 61, 62, 63 | Mic volume 0-15, sidetone 0-10, volume limiter 0/1 |
| `A0` | 1, 2 | Auto-off minutes (0 is never), mute light 0/1/4/10 |
| `36` | 1 | Wireless mode: 0 range, 1 speed |

Replies keep stale bytes from earlier
replies after their own fields, so only the listed offsets may be read. Other
programs' replies can arrive on the same handle and must be skipped.

Settings are changed with `00`, a command and the value. All six were tested on
the real headset by changing, reading back and restoring:

| Command | Setting | Values |
|---|---|---|
| `37` | Mic volume | 0-15 |
| `39` | Sidetone | 0-10 |
| `A3` | Auto-off | minutes, 0 is never |
| `AE` | Mute light | 0, 1, 4, 10 |
| `35` | Wireless mode | 0 range, 1 speed |
| `27` | Volume limiter | 0, 1 |

Nothing else may be sent.

## Not included

Equalizer, ChatMix, Bluetooth status, mic mute, firmware version,
other headsets.

## Credits

Protocol facts come from HeadsetControl and Linux Arctis Manager. No code is
copied from either; HeadsetControl is GPL-3.0.
