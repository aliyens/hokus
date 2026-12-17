use crate::config::Modifiers;
use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, CallbackResult, EventField,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

pub struct EngineState {
    pub ready: AtomicBool,
    keys: Mutex<Keys>,
}

#[derive(Default)]
struct Keys {
    trigger: Option<u16>,
    chord: CGEventFlags,
    held: bool,
    sent: CGEventFlags,
}

impl Modifiers {
    pub fn flags(self) -> CGEventFlags {
        use CGEventFlags as F;
        let mut flags = F::empty();
        flags.set(F::CGEventFlagControl, self.include_control);
        flags.set(F::CGEventFlagAlternate, self.include_option);
        flags.set(F::CGEventFlagCommand, self.include_command);
        flags.set(F::CGEventFlagShift, self.include_shift);
        flags.set(F::CGEventFlagSecondaryFn, self.include_fn);
        flags
    }
}

impl EngineState {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            ready: AtomicBool::new(false),
            keys: Mutex::default(),
        })
    }

    pub fn configure(&self, trigger: Option<u16>, chord: CGEventFlags) {
        let mut keys = self.keys.lock().unwrap();
        if keys.trigger != trigger || keys.chord != chord {
            keys.release();
        }
        keys.trigger = trigger;
        keys.chord = chord;
    }
}

impl Keys {
    fn without_trigger(&self, mut flags: CGEventFlags) -> CGEventFlags {
        // macOS marks F18 (our Caps Lock proxy) as a function key.
        if matches!(self.trigger, Some(0x3f | 0x4f)) {
            flags.remove(CGEventFlags::CGEventFlagSecondaryFn);
        } else if let Some((mask, side, other)) = self.trigger.and_then(modifier_masks) {
            flags.remove(CGEventFlags::from_bits_retain(side));
            if flags.bits() & other == 0 {
                flags.remove(mask);
            }
        }
        flags
    }

    fn release(&mut self) {
        self.held = false;
        if !self.sent.is_empty() {
            extern "C" {
                fn CGEventSourceFlagsState(state: i32) -> u64;
            }
            // HIDSystemState excludes the session-level events we synthesize.
            let physical = unsafe { CGEventSourceFlagsState(1) };
            self.transition(CGEventFlags::from_bits_retain(physical), |event| {
                event.post(CGEventTapLocation::Session)
            });
        }
    }

    fn transition(&mut self, flags: CGEventFlags, mut emit: impl FnMut(&CGEvent)) {
        use CGEventFlags as F;
        let modifiers = [
            (0x3b, F::CGEventFlagControl),
            (0x3a, F::CGEventFlagAlternate),
            (0x37, F::CGEventFlagCommand),
            (0x38, F::CGEventFlagShift),
            (0x3f, F::CGEventFlagSecondaryFn),
        ];
        let Ok(source) = CGEventSource::new(CGEventSourceStateID::Private) else {
            return;
        };
        let flags = self.without_trigger(flags);
        let mut current = flags | self.sent;
        for i in 0..modifiers.len() {
            let (code, mask) = modifiers[if self.held {
                i
            } else {
                modifiers.len() - 1 - i
            }];
            if self.held {
                if current.contains(mask) || !self.chord.contains(mask) {
                    continue;
                }
            } else if !self.sent.contains(mask) {
                continue;
            } else if flags.contains(mask) {
                self.sent.remove(mask);
                continue;
            }
            let Ok(event) = CGEvent::new_keyboard_event(source.clone(), code, self.held) else {
                continue;
            };
            self.sent.set(mask, self.held);
            current.set(mask, self.held || flags.contains(mask));
            event.set_type(CGEventType::FlagsChanged);
            event.set_flags(current);
            emit(&event);
        }
    }

    fn handle(&mut self, key: u16, kind: CGEventType, flags: CGEventFlags) -> Option<CGEventFlags> {
        if self.trigger == Some(key) {
            self.held = match kind {
                CGEventType::KeyDown => true,
                CGEventType::FlagsChanged => modifier_down(key, flags),
                _ => false,
            };
            return None;
        }
        if !self.held {
            return Some(flags);
        }
        Some(self.without_trigger(flags) | self.chord)
    }
}

fn modifier_masks(key: u16) -> Option<(CGEventFlags, u64, u64)> {
    use CGEventFlags as F;
    // NX_DEVICE masks distinguish a release while the opposite modifier stays held.
    Some(match key {
        0x36 => (F::CGEventFlagCommand, 0x10, 0x08),
        0x37 => (F::CGEventFlagCommand, 0x08, 0x10),
        0x38 => (F::CGEventFlagShift, 0x02, 0x04),
        0x3c => (F::CGEventFlagShift, 0x04, 0x02),
        0x3a => (F::CGEventFlagAlternate, 0x20, 0x40),
        0x3d => (F::CGEventFlagAlternate, 0x40, 0x20),
        0x3b => (F::CGEventFlagControl, 0x01, 0x2000),
        0x3e => (F::CGEventFlagControl, 0x2000, 0x01),
        _ => return None,
    })
}

fn modifier_down(key: u16, flags: CGEventFlags) -> bool {
    let Some((generic, side, other)) = modifier_masks(key) else {
        return key == 0x3f && flags.contains(CGEventFlags::CGEventFlagSecondaryFn);
    };
    flags.contains(generic) && (flags.bits() & (side | other) != other)
}

pub fn start(state: Arc<EngineState>) -> Result<(), String> {
    std::thread::Builder::new()
        .name("hokus-event-tap".into())
        .spawn(move || {
            let mut warned = false;
            let tap = loop {
                let callback_state = Arc::clone(&state);
                match CGEventTap::new(
                    CGEventTapLocation::HID,
                    CGEventTapPlacement::HeadInsertEventTap,
                    CGEventTapOptions::Default,
                    vec![
                        CGEventType::KeyDown,
                        CGEventType::KeyUp,
                        CGEventType::FlagsChanged,
                    ],
                    move |proxy, kind, event| {
                        if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
                            callback_state.ready.store(false, Ordering::Relaxed);
                            callback_state.keys.lock().unwrap().release();
                            CFRunLoop::get_current().stop();
                            return CallbackResult::Keep;
                        }
                        let keycode = event
                            .get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE)
                            as u16;
                        let flags = event.get_flags();
                        let mut keys = callback_state.keys.lock().unwrap();
                        let held = keys.held;
                        match keys.handle(keycode, kind, flags) {
                            None => {
                                if held != keys.held {
                                    keys.transition(flags, |event| event.post_from_tap(proxy));
                                }
                                return CallbackResult::Drop;
                            }
                            Some(updated) if updated != flags => event.set_flags(updated),
                            _ => {}
                        }
                        CallbackResult::Keep
                    },
                ) {
                    Ok(tap) => break tap,
                    Err(_) => {
                        if !warned {
                            eprintln!("Hokus could not create CGEventTap; waiting for Input Monitoring and Accessibility permission.");
                            warned = true;
                        }
                        std::thread::sleep(std::time::Duration::from_secs(2));
                    }
                }
            };

            unsafe {
                let source = tap
                    .mach_port()
                    .create_runloop_source(0)
                    .expect("CGEventTap run loop source");
                CFRunLoop::get_current().add_source(&source, kCFRunLoopCommonModes);
                loop {
                    tap.enable();
                    state.ready.store(true, Ordering::Relaxed);
                    CFRunLoop::run_current();
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[test]
fn caps_lock_emits_and_releases_the_chord_without_a_second_key() {
    use CGEventFlags as F;
    for shift in [false, true] {
        let mut keys = Keys {
            trigger: crate::config::trigger_keycode("CapsLock"),
            chord: Modifiers {
                include_shift: shift,
                ..Default::default()
            }
            .flags(),
            ..Keys::default()
        };
        let mut events = Vec::new();
        let mut collect = |event: &CGEvent| {
            assert!(matches!(event.get_type(), CGEventType::FlagsChanged));
            events.push((
                event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE),
                event.get_flags(),
            ));
        };
        for kind in [CGEventType::KeyDown, CGEventType::KeyUp] {
            assert!(keys.handle(0x4f, kind, F::empty()).is_none());
            keys.transition(F::CGEventFlagSecondaryFn, &mut collect);
        }
        let codes: Vec<_> = events.iter().map(|(code, _)| *code).collect();
        assert_eq!(
            codes,
            if shift {
                vec![59, 58, 55, 56, 56, 55, 58, 59]
            } else {
                vec![59, 58, 55, 55, 58, 59]
            }
        );
        let mut expected = F::CGEventFlagCommand | F::CGEventFlagAlternate | F::CGEventFlagControl;
        expected.set(F::CGEventFlagShift, shift);
        assert_eq!(events[events.len() / 2 - 1].1, expected);
        assert_eq!(events.last().unwrap().1, F::empty());
    }
}

#[test]
fn caps_lock_sends_only_selected_flags_and_releases_fn() {
    use CGEventFlags as F;
    let mut keys = Keys {
        trigger: Some(0x4f),
        chord: Modifiers::default().flags(),
        ..Default::default()
    };
    let function = F::CGEventFlagSecondaryFn;
    keys.handle(0x4f, CGEventType::KeyDown, function);
    assert_eq!(
        keys.handle(0, CGEventType::KeyDown, function),
        Some(keys.chord)
    );
    keys.chord = function | F::CGEventFlagShift;
    let mut events = Vec::new();
    assert_eq!(
        keys.handle(0, CGEventType::KeyDown, F::empty()),
        Some(keys.chord)
    );
    for kind in [CGEventType::KeyDown, CGEventType::KeyUp] {
        keys.handle(0x4f, kind, function);
        keys.transition(function, |event| events.push(event.get_flags()));
    }
    assert_eq!(
        events,
        [
            F::CGEventFlagShift,
            keys.chord,
            F::CGEventFlagShift,
            F::empty()
        ]
    );
}

#[test]
fn removes_only_trigger_and_never_releases_physical_control() {
    use CGEventFlags as F;
    let mut keys = Keys {
        trigger: Some(0x38),
        held: true,
        ..Default::default()
    };
    let shift = F::CGEventFlagShift;
    assert!(!keys
        .handle(0, CGEventType::KeyDown, shift)
        .unwrap()
        .contains(shift));
    assert!(keys
        .without_trigger(shift | F::from_bits_retain(6))
        .contains(shift));
    keys.trigger = Some(0x3f);
    let flags = keys
        .handle(0, CGEventType::KeyDown, shift | F::CGEventFlagSecondaryFn)
        .unwrap();
    assert!(flags.contains(shift) && !flags.contains(F::CGEventFlagSecondaryFn));
    keys.held = false;
    keys.sent = F::CGEventFlagControl | F::CGEventFlagCommand;
    let mut released = Vec::new();
    keys.transition(F::CGEventFlagControl, |event| {
        released.push(event.get_flags())
    });
    assert_eq!(released, [F::CGEventFlagControl]);
    assert!(keys.sent.is_empty());
}

#[test]
fn modifiers_drop_trigger_and_reset_on_disable_or_change() {
    use CGEventFlags as F;
    use CGEventType::*;
    let state = EngineState::new();
    let chord = Modifiers::default().flags();
    for (key, flag) in [
        (0x38, F::CGEventFlagShift),
        (0x3d, F::CGEventFlagAlternate),
        (0x3b, F::CGEventFlagControl),
        (0x36, F::CGEventFlagCommand),
        (0x3f, F::CGEventFlagSecondaryFn),
    ] {
        state.configure(Some(key), chord);
        let mut keys = state.keys.lock().unwrap();
        assert!(keys.handle(key, FlagsChanged, flag).is_none());
        assert!(keys
            .handle(0, KeyDown, F::empty())
            .unwrap()
            .contains(F::CGEventFlagCommand));
        assert!(keys.handle(key, FlagsChanged, F::empty()).is_none());
        assert!(!keys.held);
        keys.handle(key, FlagsChanged, flag);
        drop(keys);
        state.configure(None, F::empty());
        state.configure(Some(key), chord);
        assert!(!state.keys.lock().unwrap().held);
    }
    state.configure(Some(0x4f), chord);
    assert!(state
        .keys
        .lock()
        .unwrap()
        .handle(0x4f, KeyDown, F::empty())
        .is_none());
    state.configure(Some(0x36), chord);
    assert!(!state.keys.lock().unwrap().held);
}
