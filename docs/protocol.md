# How the Arctis Nova 5 dongle talks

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

Settings are changed with `00`, a command and the value. Reading a value back
only shows what the dongle stored, not what the headset does:

| Command | Setting | Values |
|---|---|---|
| `37` | Mic volume | 0-15 |
| `39` | Sidetone | 0-10 |
| `A3` | Auto-off | minutes, 0 is never |
| `AE` | Mute light | 0, 1, 4, 10 |
| `35` | Wireless mode | 0 range, 1 speed |
| `27` | Volume limiter | 0, 1 |

| `09` | Save | none |

NovaGlance offers sidetone only up to 5. With the mic pushed in and the volume
wheel at its maximum, 10 howled painfully on a real headset.

Without `09` a change works at once but is lost when the headset is switched
off. NovaGlance sends it 2 seconds after the last change, and sends nothing else.

Checked by ear and eye on a real Nova 5 (dongle 1.10, headset 1.7) on
2027-01-01: sidetone, the mute light, and that `35` restarts the headset after
about 4 seconds. Mic volume, auto-off and the limiter were only read back.

On that day the headset at first ignored every command, although the dongle
stored them. Restarting both did not help. It began to obey after sidetone was
changed once in the Arctis Companion phone app. Why is not known.

## Charging

While the headset is switched on, the power byte stays at 3 even when it is
charging; only the level climbs, by 1 to 7 percent every two minutes. So a rise
of 2 above the lowest level since connecting counts as charging. It ends after 3
readings in a row below the peak, or after 20 minutes without a rise below 95%.

## Credits

The commands come from
[HeadsetControl](https://github.com/Sapd/HeadsetControl) and
[Linux Arctis Manager](https://github.com/elegos/Linux-Arctis-Manager). No code
was copied from either.
