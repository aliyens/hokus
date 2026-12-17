# Physical keyboard checks (macOS)

Run from the project root. The receiver is a separate AppKit window. Click it
if necessary, then follow its instructions within 25 seconds.

1. Launch the new Hokus build. Enable Hyper with Caps Lock and select only
   Control, Option and Command. Grant both permissions and wait for Active.
   Run `HOKUS_PHYSICAL=hyper cargo test physical_hyper -- --ignored --nocapture`.
   Hold Caps Lock, tap J, release Caps Lock, then tap J again. The receiver
   requires modifier-down events, ⌃⌥⌘ on J down and up, a release event,
   then an unmodified J. Avoid a global shortcut bound to that chord.
2. Quit Hokus normally. Run
   `HOKUS_PHYSICAL=mute cargo test physical_top_row -- --ignored --nocapture`.
   The test temporarily maps Mute to F19 globally. Press and release Mute
   without Fn (with Fn if standard function keys are enabled). The test checks
   the registry, F19 down/up in the receiver, and restoration of the original
   mappings. Let it finish or time out. If interrupted, launch Hokus to recover.

For a manual cross-check, use macOS Keyboard Viewer to check that all three
modifiers light up and release. Repeat while holding a physical Shift key;
Shift should stay down until you release it. Verify that Mute works as before.
