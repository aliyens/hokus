use block2::RcBlock;
use core_foundation::{
    base::TCFType,
    runloop::{kCFRunLoopDefaultMode, CFRunLoop},
};
use io_kit_sys::hid::device::IOHIDDeviceConformsTo;
use io_kit_sys::hid::manager::{
    kIOHIDManagerOptionNone, IOHIDManagerCreate, IOHIDManagerOpen,
    IOHIDManagerRegisterDeviceMatchingCallback, IOHIDManagerRegisterDeviceRemovalCallback,
    IOHIDManagerScheduleWithRunLoop, IOHIDManagerSetDeviceMatching,
};
use objc2::rc::Retained;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use std::{
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

static PENDING: AtomicBool = AtomicBool::new(false);
pub static TERMINATING: AtomicBool = AtomicBool::new(false);

extern "C" fn terminate(_: libc::c_int) {
    TERMINATING.store(true, Ordering::Relaxed);
}

pub fn register_shutdown(keyboard: std::sync::Arc<super::keyboard::Keyboard>) {
    let callback = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
        if let Err(error) = keyboard.stop() {
            eprintln!("Could not restore keyboard settings: {error}");
        }
    });
    unsafe {
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(signal, terminate as *const () as libc::sighandler_t);
        }
        let observer = NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(objc2_app_kit::NSApplicationWillTerminateNotification),
                None,
                None,
                &callback,
            );
        std::mem::forget(observer);
    }
}

pub fn take_pending() -> bool {
    PENDING.swap(false, Ordering::Relaxed)
}

unsafe extern "C" fn keyboard_connected(
    _context: *mut std::ffi::c_void,
    _result: i32,
    _sender: *mut std::ffi::c_void,
    _device: io_kit_sys::hid::base::IOHIDDeviceRef,
) {
    if IOHIDDeviceConformsTo(_device, 1, 6) == 0 {
        return;
    }
    PENDING.store(true, Ordering::Relaxed);
}

pub fn start() -> Result<(), String> {
    std::thread::Builder::new()
        .name("hokus-hid-watchdog".into())
        .spawn(move || unsafe {
            let manager = IOHIDManagerCreate(ptr::null_mut(), kIOHIDManagerOptionNone);
            if manager.is_null() {
                eprintln!("Hokus could not create an IOHIDManager");
                return;
            }
            IOHIDManagerSetDeviceMatching(manager, ptr::null());
            IOHIDManagerRegisterDeviceMatchingCallback(
                manager,
                keyboard_connected,
                ptr::null_mut(),
            );
            IOHIDManagerRegisterDeviceRemovalCallback(manager, keyboard_connected, ptr::null_mut());
            let run_loop = CFRunLoop::get_current();
            IOHIDManagerScheduleWithRunLoop(
                manager,
                run_loop.as_concrete_TypeRef(),
                kCFRunLoopDefaultMode,
            );
            if IOHIDManagerOpen(manager, kIOHIDManagerOptionNone) != 0 {
                eprintln!("Hokus could not open IOHIDManager");
                return;
            }
            CFRunLoop::run_current();
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn register_wake() {
    let workspace = NSWorkspace::sharedWorkspace();
    let center: Retained<NSNotificationCenter> = workspace.notificationCenter();
    let callback = RcBlock::new(move |_notification: std::ptr::NonNull<NSNotification>| {
        PENDING.store(true, Ordering::Relaxed);
    });
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceDidWakeNotification),
            None,
            None,
            &callback,
        )
    };
    std::mem::forget(observer);
}
