use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSImage, NSWindowStyleMask};
use objc2_foundation::{NSData, NSSize, NSString};
use tray_icon::Icon;

pub fn observe_minimize(notify: impl Fn() + 'static) {
    let callback = block2::RcBlock::new(
        move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| notify(),
    );
    let observer = unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(objc2_app_kit::NSWindowDidMiniaturizeNotification),
                None,
                None,
                &callback,
            )
    };
    std::mem::forget(observer);
}

pub fn set_accessory(accessory: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if accessory {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    app.setActivationPolicy(policy);
    if !accessory {
        const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dock.png"));
        let data = NSData::with_bytes(ICON);
        if let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) {
            unsafe { app.setApplicationIconImage(Some(&icon)) };
        }
        app.activate();
    }
}

pub fn configure_titlebar() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // The status item can precede Settings in AppKit's window list.
    if let Some(window) = app
        .windows()
        .iter()
        .find(|window| window.styleMask().contains(NSWindowStyleMask::Titled) && window.isVisible())
    {
        window.setStyleMask(window.styleMask() | NSWindowStyleMask::FullSizeContentView);
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(objc2_app_kit::NSWindowTitleVisibility::Hidden);
    }
}

pub fn symbol_icon(name: &str) -> Result<Icon, String> {
    let symbol_name = NSString::from_str(name);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&symbol_name, None)
        .ok_or_else(|| format!("unknown SF Symbol: {name}"))?;
    image.setSize(NSSize::new(18.0, 18.0));
    let tiff = image
        .TIFFRepresentation()
        .ok_or_else(|| "could not render SF Symbol".to_string())?;
    let bitmap = image::load_from_memory_with_format(&tiff.to_vec(), image::ImageFormat::Tiff)
        .map_err(|error| error.to_string())?;
    let bitmap = bitmap.resize_exact(36, 36, image::imageops::FilterType::Lanczos3);
    Icon::from_rgba(bitmap.to_rgba8().into_raw(), 36, 36).map_err(|error| error.to_string())
}
