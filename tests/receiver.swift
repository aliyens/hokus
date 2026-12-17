import AppKit

// Only inspect events delivered to this window, downstream of the Hokus tap.
let hyper = CommandLine.arguments.last == "hyper"
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let window = NSWindow(contentRect: NSMakeRect(0, 0, 560, 100), styleMask: [.titled],
                      backing: .buffered, defer: false)
window.title = "Hokus physical keyboard check"
let label = NSTextField(labelWithString: hyper
    ? "Hold Caps Lock, tap J, release Caps Lock, then tap J again."
    : "Press and release the printed Mute key.")
label.frame = NSMakeRect(25, 36, 510, 26)
window.contentView = label
window.center()
window.makeKeyAndOrderFront(nil)
app.activate(ignoringOtherApps: true)

let chord: NSEvent.ModifierFlags = [.command, .option, .control]
let mask = chord.union([.shift, .function, .capsLock])
var pressed = false
var released = false
var sawChord = false
var sawRelease = false
let monitor = NSEvent.addLocalMonitorForEvents(matching: [.flagsChanged, .keyDown, .keyUp]) { event in
    let flags = event.modifierFlags.intersection(mask)
    if hyper && event.type == .flagsChanged {
        if flags == chord { sawChord = true }
        if released && flags.isEmpty { sawRelease = true }
    }
    if event.keyCode == (hyper ? 38 : 80) {
        if event.type == .keyDown && !event.isARepeat {
            if !hyper || (sawChord && flags == chord) { pressed = true }
            if hyper && sawRelease && flags.isEmpty { exit(0) }
        }
        if event.type == .keyUp && pressed {
            if !hyper { exit(0) }
            if flags == chord { released = true }
        }
    }
    return nil
}
DispatchQueue.main.asyncAfter(deadline: .now() + 25) {
    print("Timed out waiting for the expected key and modifier sequence.")
    exit(1)
}
app.run()
exit(1)
