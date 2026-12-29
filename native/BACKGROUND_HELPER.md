# Native background helper

`Hokus.app/Contents/MacOS/hokus` is the small, resident native process. It owns the menu bar item, the C keyboard event tap, and the wake watchdog. The Blood executable is bundled as `hokus-settings` and is used for Settings and short configuration/recovery operations.

When Settings opens, the helper pauses its event tap and launches `hokus-settings --settings-session`. That process uses the existing Blood config and HID recovery code. Closing Settings exits the Blood process; the helper reloads config, refreshes the HID mappings, and resumes its event tap. A separate helper lock prevents duplicate menu bar processes. Clean helper shutdown asks the Blood one-shot mode to restore its recovery journal.

## Build and benchmark

```sh
./bundle.sh
```

On this Apple Silicon Mac, macOS 27.2.1, measured 2026-12-30 with a disabled test config after the Settings process was closed:

| Process | Footprint | CPU (idle sample) | Threads |
| --- | ---: | ---: | ---: |
| Blood Hokus, tray only | 30 MB | 0.1% | 5 |
| Integrated native helper, Settings closed | 12–13 MB | 0.1% | 7 |
| Blood Settings process, window open | 142 MB | 1.0% | 7 |

The resident helper uses about 18 MB less footprint than the previous Blood-only background process, a 60% reduction. It is 2–3 MB above the 10 MB target. This comparison used the same machine and an inactive configuration; the physical-key path still needs validation with the user's Accessibility and Input Monitoring grants.

The Settings process measured **142 MB** after its window settled, with about **1.0% CPU** and **7 threads**. The prior Rust README reports about **43 MB** with Settings open. Its measurement method is not documented, so treat that comparison as directional; the Blood UI's footprint report attributes about 49 MB to graphics backing and 48 MB to CGImage allocations.

## What is and is not measured

The helper's background process starts the C event tap and loads the effective trigger and modifier chord produced by the Blood config path. Blood performs the existing `hidutil` mapping and recovery-journal work at helper startup, after Settings closes, and when the tray toggle changes. The GUI process is separate and is not included in the 12 MB background measurement.

The one-shot modes and Settings-session exit were exercised with a temporary HOME. A physical keyboard remap and menu-bar click-through were not exercised in that isolated run. Permission checks run when the helper starts, after Settings closes, after a config change, and after wake. The ad-hoc signed app also needs to be moved to `/Applications` before enabling its login item.
