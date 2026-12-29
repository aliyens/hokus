# Hokus

A lightweight macOS menu bar utility that turns Caps Lock into a Hyper key and lets you customize your keyboard’s top-row controls.

The Settings app is written in **Blood** (`0.0.26`). A small native macOS helper owns the always-on menu bar, keyboard event tap, and wake watchdog; it starts the Blood Settings process only when requested.

> ⚠️ **Vibecode warning:** Hokus requests powerful macOS keyboard permissions and changes global keyboard mappings. Review the code, keep backups, and try it only if you’re comfortable recovering your keyboard settings.

## Features

- **Hyper Key** — Hold Caps Lock to activate `⌃ Control` + `⌥ Option` + `⌘ Command`.
- **Optional Shift & Fn** — Include `⇧ Shift` and/or `fn Function` in your Hyper combination.
- **Custom Triggers** — Choose Caps Lock, Right Command, Fn / Globe, or pick another physical key.
- **Top Row Remapping** — Customize brightness, media, volume, Spotlight, Dictation, and other system controls without holding Fn.
- **Menu Bar Customization** — Choose the adaptive Hokus icon, emoji/text, SF Symbols, or custom PNG/ICO images.
- **Start at Login** — Launch the menu bar helper automatically via `SMAppService` without opening Settings (macOS 13+).
- **Automatic Recovery** — Reapply mappings after sleep and keyboard reconnection, with durable atomic recovery journals (`fsync` + rename) for interrupted sessions.

## Screenshots

| Hyper key | Top row |
|---|---|
| ![Hyper key settings](screenshots/hyper-key.png) | ![Top row settings](screenshots/top-row.png) |

![General settings](screenshots/general.png)

## Requirements

- macOS 15+ (Apple Silicon `arm64`)
- Blood `0.0.26` (`~/.blood/bin/blood`)
- Xcode Command Line Tools (`clang`, `sips`, `iconutil`, `codesign`)

## Building

```bash
./bundle.sh
```

The application is generated at:

```text
target/release/Hokus.app
```

Measured size for the release build: **3.5 MB** app bundle (**2.2 MB** Blood Settings executable plus a 103 KB native helper), down from ~6.1 MB in the previous Rust/`iced` build.

The resident native helper measured **12 MB** footprint after Settings closed, compared with **30 MB** for the tray-only Blood process on this machine. See [native/BACKGROUND_HELPER.md](native/BACKGROUND_HELPER.md) for the benchmark and scope.

With Settings open, the separate Blood UI process measured **142 MB** physical footprint (about 1.0% CPU). The old Rust README reports about 43 MB in its Settings-open state, though its metric isn't specified there; the current UI's graphics and CGImage allocations appear to account for much of the difference.

Launch it with:

```bash
open target/release/Hokus.app
```

Move `Hokus.app` into `/Applications` before enabling Start at Login.

## Permissions

Hokus requires the following macOS permissions under **System Settings → Privacy & Security**:

| Permission | Purpose |
|---|---|
| Accessibility | Modify keyboard events |
| Input Monitoring | Detect keyboard input |

## Configuration

| File | Purpose |
|---|---|
| `~/.config/hokus/config.toml` | User preferences (compatible with legacy Rust Hokus configs) |
| `~/.config/hokus/hidutil-recovery.toml` | Durable keyboard mapping recovery journal |
| `~/Library/LaunchAgents/com.user.hokus.plist` | Legacy login agent (migrated automatically on launch) |

## Development

```bash
blood check
blood lint
blood test --skip-tag bench
blood test --tag bench --release --show-output
```

Event-tap chord transition micro-benchmark (`2,000,000` events, `--release`):
- C hot path (`hokus_c_chord_handle`): **~6 ns/op**
- Blood chord handler (`blood_chord_handle`): **~10 ns/op**

*(Note: `blood_chord_handle` was measured Blood-to-Blood, not via foreign pthread callback into Blood. The live `CGEventTap` pthread uses `hokus_c_chord_handle`, posting synthesized events after releasing the mutex.)*

For physical keyboard verification (macOS), see [tests/README.md](tests/README.md) and [tests/receiver.swift](tests/receiver.swift).

## Project Structure

```text
hokus/
├── assets/
│   ├── icon.png
│   └── menubar.png
├── native/
│   ├── background_helper.m
│   ├── build-background-helper.sh
│   ├── macos_shim.h
│   ├── macos_shim.m
│   └── BACKGROUND_HELPER.md
├── src/
│   ├── chord_engine.blood
│   ├── chord_engine_tests.blood
│   ├── config.blood
│   ├── config_tests.blood
│   ├── hidutil.blood
│   ├── hidutil_tests.blood
│   ├── main.blood
│   ├── native.blood
│   ├── services.blood
│   ├── targets.blood
│   ├── top_row.blood
│   ├── top_row_tests.blood
│   ├── ui.blood
│   └── ui_tests.blood
├── tests/
│   ├── README.md
│   └── receiver.swift
├── package.blood
├── package.lock
└── bundle.sh
```

## Known Limitations

- macOS only (Apple Silicon).
- Blood `0.0.26` is pre-alpha.
- Top-row behavior may vary between keyboard models.
- Keyboard mappings apply globally.
- Locally built applications are ad-hoc signed, not notarized.
- The native helper was resource-benchmarked with remapping disabled; verify keyboard behavior with macOS permissions and physical keys before relying on it.
