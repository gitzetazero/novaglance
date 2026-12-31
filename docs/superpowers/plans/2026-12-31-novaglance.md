# NovaGlance Implementation Plan

> **For agentic workers:** the user approved the build directly, so this plan is executed inline in the same session.

**Goal:** A Windows tray app that shows the Arctis Nova 5's battery and changes its settings.

**Architecture:** One thread waits on Windows messages and two USB channels. Packet decoding, the question/answer order, wording, alert rule and shape drawing are pure and unit tested. Windows calls stay in `hid`, `paint`, `tray`, `window` and `main`.

**Tech Stack:** Rust 2024 without the standard library, `windows-sys` 0.59 (ships its own import library, so no extra build tools).

**Spec:** `docs/superpowers/specs/2026-12-31-novaglance-design.md`

## Global Constraints

- Only the commands listed in the spec may be sent.
- Check every 10 s. No checks without a dongle.
- Low battery: 20% or less. Re-arm on charging or above 25%.
- No network access. No C compiler needed. Own source is MIT.

## Review Focus

1. Another program's reply arrives first: skipped, not shown as an error.
2. Dongle pulled out mid-read: "not plugged in", no crash, recovers.
3. Battery byte above 100, or a short reply: reported as unreadable, not shown.
4. Battery wobbling 20/21/20: one notification only.
5. App started twice: the second copy exits.

## Files

- `src/protocol.rs`: commands and decoding
- `src/session.rs`: what to ask next, what we know, what to forget
- `src/view.rs`: wording
- `src/alerts.rs`: what is worth a notification
- `src/life.rs`: measured battery life
- `src/anim.rs`, `src/logo.rs`, `src/digits.rs`, `src/chime.rs`: motion, icon and sounds
- `src/popup.rs`: popups
- `src/canvas.rs`: anti-aliased shapes
- `src/hid.rs`: finding, opening and reading the dongle
- `src/paint.rs`, `src/tray.rs`, `src/window.rs`, `src/main.rs`: Windows side
- `src/charge.rs`: noticing that the headset charges
- `src/lang.rs`, `lang/`, `build.rs`: languages
- `src/startup.rs`: starting with Windows
- `setup/`: the wizard, and `pack`, which builds the installer
- `README.md`, `LICENSE`

## Tasks

- [x] **1. Protocol**, tested with replies captured from the real headset, plus short frames and out-of-range values.
- [x] **2. Session**: other programs' replies skipped; silence reported; nothing but the battery asked while closed; old values dropped when the headset goes away.
- [x] **3. Wording, alert, shapes**: `Nova 5: 25%, on battery`; 21, 20, 19, 21, 20 alerts once; shape edges and clipping.
- [x] **4. Windows side**: dongle, tray, window, single copy.
- [x] **5. Verify**: tests, clippy, fmt, release build, window compared with raw replies, memory and CPU measured closed and open.
- [x] **6. README, license.**
- [x] **7. Charging by level**, tested with the recorded charge.
- [x] **8. Languages, option sounds, connected popup, options page.**
- [x] **9. Setup wizard**: installs twice and removes in a test; other files stay.
