# Physical keyboard checks (macOS)

Run from the project root. The receiver is a separate AppKit window. Click it
if necessary, then follow its instructions within 25 seconds.

1. Launch Hokus. Enable Hyper with Caps Lock and select only Control, Option
   and Command. Grant both permissions and wait for Active. Run
   `swift tests/receiver.swift hyper`. Hold Caps Lock, tap J, release Caps Lock,
   then tap J again. The receiver checks modifier-down events, ⌃⌥⌘ on J down
   and up, release, then an unmodified J. Avoid a global shortcut bound to
   that chord.
2. In Hokus, map Mute to F19 and keep Hokus running. Run
   `swift tests/receiver.swift mute`. Press and release Mute without Fn (with
   Fn if standard function keys are enabled). The receiver checks for F19
   down/up. Restore the original Mute setting in Hokus afterward. If Hokus is
   interrupted while applying mappings, launch it again to run recovery.

For a manual cross-check, use macOS Keyboard Viewer to check that all three
modifiers light up and release. Repeat while holding a physical Shift key;
Shift should stay down until you release it. Verify that Mute works as before.
