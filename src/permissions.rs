#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDCheckAccess(request_type: u32) -> u32;
}

const LISTEN_EVENT: u32 = 1;
const ACCESS_GRANTED: u32 = 0;

pub fn check() -> (bool, bool) {
    unsafe {
        (
            AXIsProcessTrusted(),
            granted(IOHIDCheckAccess(LISTEN_EVENT)),
        )
    }
}

fn granted(access: u32) -> bool {
    access == ACCESS_GRANTED
}

#[test]
fn only_granted_allows_input_monitoring() {
    assert!(granted(0));
    assert!(!granted(1));
    assert!(!granted(2));
}

pub fn open_accessibility() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

pub fn open_input_monitoring() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
        .spawn();
}
