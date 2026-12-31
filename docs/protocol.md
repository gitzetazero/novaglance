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

NovaGlance sends nothing else.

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
