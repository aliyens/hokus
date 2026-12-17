use block2::RcBlock;
use objc2_app_kit::NSApplicationDidFinishLaunchingNotification;
use objc2_foundation::{NSAppleEventManager, NSNotification, NSNotificationCenter};
use objc2_service_management::{SMAppService, SMAppServiceStatus as Status};
use std::{fs, path::PathBuf};

pub fn observe_launch(open: impl Fn() + 'static) {
    // mainAppService launches without arguments. The login marker is only
    // available while AppKit handles the initial Open Application event.
    let callback = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
        let login = NSAppleEventManager::sharedAppleEventManager()
            .currentAppleEvent()
            .and_then(|event| event.paramDescriptorForKeyword(u32::from_be_bytes(*b"prdt")))
            .is_some_and(|data| data.enumCodeValue() == u32::from_be_bytes(*b"lgit"));
        if !login {
            open();
        }
    });
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationDidFinishLaunchingNotification),
            None,
            None,
            &callback,
        )
    };
    std::mem::forget(observer);
}

fn status() -> Status {
    if !objc2::available!(macos = 13.0) {
        return Status::NotFound;
    }
    unsafe { SMAppService::mainAppService().status() }
}

pub fn enabled() -> bool {
    status() == Status::Enabled
}

fn legacy_agent() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/LaunchAgents/com.user.hokus.plist"))
}

pub fn migrate() -> Result<(), String> {
    if legacy_agent().is_some_and(|path| path.is_file()) {
        change(true, false)?;
    }
    Ok(())
}

pub fn set(enable: bool) -> Result<(), String> {
    change(enable, true)
}

fn change(enable: bool, interactive: bool) -> Result<(), String> {
    if !objc2::available!(macos = 13.0) {
        return Err("Open at Login requires macOS 13 or later.".into());
    }
    unsafe {
        let service = SMAppService::mainAppService();
        let previous = service.status();
        if enable && matches!(previous, Status::NotRegistered | Status::NotFound) {
            service
                .registerAndReturnError()
                .map_err(|e| e.localizedDescription().to_string())?;
        } else if !enable && matches!(previous, Status::Enabled | Status::RequiresApproval) {
            service
                .unregisterAndReturnError()
                .map_err(|e| e.localizedDescription().to_string())?;
        }
    }
    let current = status();
    if enable && current == Status::RequiresApproval && interactive {
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
    confirm(enable, current)?;
    if let Some(path) = legacy_agent().filter(|path| path.is_file()) {
        fs::remove_file(path).map_err(|e| format!("Could not remove the old login agent: {e}"))?;
    }
    Ok(())
}

fn confirm(enable: bool, current: Status) -> Result<(), String> {
    match (enable, current) {
        (true, Status::Enabled) | (false, Status::NotRegistered) => Ok(()),
        (true, Status::RequiresApproval) => {
            Err("Allow Hokus in System Settings → General → Login Items & Extensions.".into())
        }
        (_, Status::NotFound) => Err(
            "macOS couldn’t find Hokus in Login Items. Try opening Hokus.app from Applications."
                .into(),
        ),
        _ => Err("macOS did not confirm the login item change.".into()),
    }
}

#[test]
fn only_confirmed_login_changes_can_replace_the_legacy_agent() {
    assert!(confirm(true, Status::Enabled).is_ok());
    assert!(confirm(false, Status::NotRegistered).is_ok());
    assert!(confirm(true, Status::NotRegistered).is_err());
    assert!(confirm(true, Status::RequiresApproval).is_err());
    assert!(confirm(false, Status::Enabled).is_err());
    assert!(confirm(true, Status::NotFound).is_err());
}
