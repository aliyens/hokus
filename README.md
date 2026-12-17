# Hokus

A lightweight macOS menu bar utility that turns Caps Lock into a Hyper key and lets you customize your keyboard’s top-row controls.

Built with Rust and iced.

> ⚠️ **Vibecode warning:** Hokus is very much slop and was built with AI assistance. It requests powerful macOS keyboard permissions and changes global keyboard mappings. Review the code, keep backups, and try it only if you’re comfortable recovering your keyboard settings.

## Features

- **Hyper Key** — Hold Caps Lock to activate `⌃ Control` + `⌥ Option` + `⌘ Command`.
- **Optional Shift** — Include `⇧ Shift` in your Hyper combination.
- **Custom Triggers** — Choose Caps Lock, Right Command, Fn, or record another key.
- **Top Row Remapping** — Customize brightness, media, volume, Spotlight, Dictation, and other system controls without holding Fn.
- **Menu Bar Customization** — Choose the adaptive Hokus icon, emoji, SF Symbols, or custom images.
- **Start at Login** — Launch automatically in the background.
- **Automatic Recovery** — Reapply mappings after sleep and keyboard reconnection, with recovery for interrupted sessions.

## Screenshots

| Hyper key | Top row |
|---|---|
| ![Hyper key settings](screenshots/hyper-key.png) | ![Top row settings](screenshots/top-row.png) |

![General settings](screenshots/general.png)

## Performance

Local release-build smoke measurements on macOS 27.2.1:

| State | Memory | Idle CPU | Threads |
|---|---:|---:|---:|
| Menu bar, remapping disabled | ~18 MB | 0–0.5% | 8 |
| Settings window open | ~43 MB | 0–1.7% after settling | 18 |
| App bundle | ~6.1 MB | — | — |

These are indicative single-machine readings, not benchmarks. The process measurements used an isolated config with remapping disabled and without keyboard-monitoring permissions; active remapping may use more resources.

## Requirements

- macOS
- Rust and Cargo
- Xcode Command Line Tools

## Building

```bash
chmod +x bundle.sh
./bundle.sh
```

The application is generated at:

```text
target/release/Hokus.app
```

Launch it with:

```bash
open target/release/Hokus.app
```

Move `Hokus.app` into `/Applications` before enabling Start at Login.

## Permissions

Hokus requires the following macOS permissions:

| Permission | Purpose |
|---|---|
| Accessibility | Modify keyboard events |
| Input Monitoring | Detect keyboard input |

Grant both under **System Settings → Privacy & Security**.

## Usage

### Hyper Key

Hold Caps Lock and press another key to produce a shortcut.

| Input | Output |
|---|---|
| Caps Lock + A | ⌃ ⌥ ⌘ A |
| Caps Lock + Space | ⌃ ⌥ ⌘ Space |
| Caps Lock + A with Shift enabled | ⌃ ⌥ ⇧ ⌘ A |

Assign these combinations to shortcuts in applications such as Raycast, Alfred, or your preferred window manager.

### Top Row

Open **Settings → Top Row** and select a replacement action from the dropdown beside each control.

Choose **Default** to restore its original behavior.

## Configuration

| File | Purpose |
|---|---|
| `~/.config/hokus/config.toml` | User preferences |
| `~/.config/hokus/hidutil-recovery.toml` | Keyboard mapping recovery |
| `~/Library/LaunchAgents/com.user.hokus.plist` | Login startup |

## Development

```bash
cargo run
cargo fmt --check
cargo check
cargo test
cargo clippy --all-targets -- -D warnings
```

Run the additional read-only hardware registry test:

```bash
cargo test -- --include-ignored
```

## Project Structure

```text
hokus/
├── assets/
│   ├── icon.png
│   └── menubar.png
├── src/
│   ├── engine/
│   │   ├── event_tap.rs
│   │   ├── hidutil.rs
│   │   └── watchdog.rs
│   ├── ui/
│   │   ├── theme.rs
│   │   └── views.rs
│   ├── autostart.rs
│   ├── config.rs
│   ├── macos_app.rs
│   ├── permissions.rs
│   ├── tray.rs
│   └── main.rs
├── Cargo.toml
└── bundle.sh
```

## Known Limitations

- macOS only.
- Top-row behavior may vary between keyboard models.
- Keyboard mappings apply globally.
- Locally built applications are ad-hoc signed, not notarized.

---

