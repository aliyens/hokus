use crate::config::MenuBarIcon;
use std::{path::PathBuf, sync::LazyLock};
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};

const MENUBAR_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/menubar.png"));

#[derive(Debug, Clone, Copy)]
pub enum Action {
    ToggleEnabled,
    OpenSettings,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    enabled: CheckMenuItem,
}

impl Tray {
    pub fn new(
        is_enabled: bool,
        title: &MenuBarIcon,
        template: bool,
    ) -> Result<(Self, Option<String>), String> {
        let menu = Menu::new();
        let enabled =
            CheckMenuItem::with_id("hokus-enable", "Enable Hokus", true, is_enabled, None);
        let open = MenuItem::with_id("hokus-settings", "Open Hokus Settings...", true, None);
        let quit = MenuItem::with_id("hokus-quit", "Quit Hokus", true, None);
        for item in [&enabled as &dyn tray_icon::menu::IsMenuItem, &open, &quit] {
            menu.append(item).map_err(|e| e.to_string())?;
        }
        let mut builder = TrayIconBuilder::new()
            .with_tooltip("Hokus")
            .with_menu(Box::new(menu));
        let (initial_icon, warning) = resolve_icon(title)?;
        if let Some(icon) = initial_icon {
            builder = builder
                .with_icon(icon)
                .with_icon_as_template(template || warning.is_some());
        } else {
            builder = builder.with_title(title.value().unwrap_or_default());
        }
        let icon = builder.build().map_err(|e| e.to_string())?;
        Ok((
            Self {
                _icon: icon,
                enabled,
            },
            warning,
        ))
    }

    pub fn sync(&self, enabled: bool) {
        self.enabled.set_checked(enabled);
    }

    pub fn set_icon(&self, spec: &MenuBarIcon, template: bool) -> Result<(), String> {
        let (icon, warning) = resolve_icon(spec)?;
        if let Some(icon) = icon {
            self._icon
                .set_icon_with_as_template(Some(icon), template || warning.is_some())
                .map_err(|error| error.to_string())?;
            self._icon.set_title(Some(""));
        } else {
            self._icon
                .set_icon_with_as_template(None, false)
                .map_err(|error| error.to_string())?;
            self._icon.set_title(spec.value());
        }
        warning.map_or(Ok(()), Err)
    }

    pub fn listen(send: impl Fn(Action) + Send + Sync + 'static) {
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| match event.id.as_ref() {
            "hokus-enable" => send(Action::ToggleEnabled),
            "hokus-settings" => send(Action::OpenSettings),
            "hokus-quit" => send(Action::Quit),
            _ => {}
        }));
    }
}

fn resolve_icon(spec: &MenuBarIcon) -> Result<(Option<Icon>, Option<String>), String> {
    match icon_for(spec) {
        Ok(icon) => Ok((icon, None)),
        Err(e) if spec != &MenuBarIcon::Default => Ok((
            icon_for(&MenuBarIcon::Default)?,
            Some(format!("Using default icon: {e}")),
        )),
        Err(e) => Err(e),
    }
}

fn icon_for(spec: &MenuBarIcon) -> Result<Option<Icon>, String> {
    if spec.value().is_some_and(|v| v.trim().is_empty()) {
        return Err("Enter an icon or text".into());
    }
    if matches!(spec, MenuBarIcon::Default) {
        static DEFAULT: LazyLock<Result<Icon, String>> = LazyLock::new(|| {
            let runtime_icon = std::env::current_exe()
                .ok()
                .and_then(|path| path.parent()?.parent().map(PathBuf::from))
                .map(|contents| contents.join("Resources/menubar.png"))
                .filter(|path| path.is_file())
                .and_then(|path| image::open(path).ok());
            let image = match runtime_icon {
                Some(image) => image,
                None => image::load_from_memory(MENUBAR_PNG)
                    .map_err(|error| format!("invalid embedded menu bar icon: {error}"))?,
            }
            .resize_exact(36, 36, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
            Icon::from_rgba(image.into_raw(), 36, 36).map_err(|error| error.to_string())
        });
        return DEFAULT.clone().map(Some);
    }
    if let MenuBarIcon::SfSymbol(name) = spec {
        return crate::macos_app::symbol_icon(name).map(Some);
    }
    if let MenuBarIcon::CustomImage(path) = spec {
        let image = image::open(path).map_err(|error| error.to_string())?;
        let image = image.resize_exact(36, 36, image::imageops::FilterType::Lanczos3);
        return Icon::from_rgba(image.to_rgba8().into_raw(), 36, 36)
            .map(Some)
            .map_err(|error| error.to_string());
    }
    Ok(None)
}

#[test]
fn missing_image_and_empty_title_use_embedded_fallback() {
    assert!(icon_for(&MenuBarIcon::Emoji("file:test".into()))
        .unwrap()
        .is_none());
    for spec in [
        MenuBarIcon::CustomImage(String::new()),
        MenuBarIcon::Emoji("  ".into()),
    ] {
        let (icon, warning) = resolve_icon(&spec).unwrap();
        assert!(icon.is_some() && warning.is_some());
    }
}
