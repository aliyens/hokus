use serde::{Deserialize, Deserializer, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    #[serde(flatten)]
    pub modifiers: Modifiers,
    pub trigger: String,
    pub suppress_native_behavior: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub f_key_mappings: Vec<KeyMapping>,
    pub top_row_mappings: Vec<KeyMapping>,
    #[serde(skip)]
    pub start_at_login: bool,
    #[serde(deserialize_with = "read_icon")]
    pub menu_bar_icon: MenuBarIcon,
    pub template_icon: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    pub include_control: bool,
    pub include_option: bool,
    pub include_command: bool,
    pub include_shift: bool,
    pub include_fn: bool,
}

impl Default for Modifiers {
    fn default() -> Self {
        Self {
            include_control: true,
            include_option: true,
            include_command: true,
            include_shift: false,
            include_fn: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum MenuBarIcon {
    #[default]
    Default,
    Emoji(String),
    SfSymbol(String),
    CustomImage(String),
}

impl MenuBarIcon {
    pub fn value(&self) -> Option<&str> {
        match self {
            Self::Default => None,
            Self::Emoji(value) | Self::SfSymbol(value) | Self::CustomImage(value) => Some(value),
        }
    }
}

fn read_icon<'de, D: Deserializer<'de>>(deserializer: D) -> Result<MenuBarIcon, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Typed(MenuBarIcon),
        Legacy(String),
    }
    use MenuBarIcon::*;
    let value = match Stored::deserialize(deserializer)? {
        Stored::Typed(icon) => return Ok(icon),
        Stored::Legacy(value) => value,
    };
    Ok(if value == "default" {
        Default
    } else if let Some(symbol) = value.strip_prefix("symbol:") {
        SfSymbol(symbol.into())
    } else if let Some(path) = value.strip_prefix("file:") {
        CustomImage(path.into())
    } else {
        Emoji(value)
    })
}

pub fn trigger_keycode(trigger: &str) -> Option<u16> {
    match trigger {
        "CapsLock" => Some(0x4f),
        "RightCommand" => Some(0x36),
        "Fn" => Some(0x3f),
        code => code
            .strip_prefix("Keycode-")?
            .parse()
            .ok()
            .filter(|key| matches!(key, 0..=9 | 11..=51 | 53..=56 | 58..=63 | 123..=126)),
    }
}

pub const F18: u64 = 0x70000006d;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyMapping {
    pub from: u64,
    pub to: u64,
}

pub fn valid_usage(value: u64) -> bool {
    // Apple packs a 16-bit usage page and a 16-bit usage into two 32-bit words.
    (1..=0xffff).contains(&(value >> 32)) && (1..=0xffff).contains(&(value & 0xffff_ffff))
}

impl KeyMapping {
    pub fn valid(&self) -> bool {
        valid_usage(self.from) && valid_usage(self.to)
    }
}

// Apple FnFunctionUsageMap, in physical order, with hidutil's 32-bit page shift.
pub const TOP_ROW: [(&str, u64); 12] = [
    ("Brightness down", 0x00ff_0000_0005),
    ("Brightness up", 0x00ff_0000_0004),
    ("Mission Control", 0xff01_0000_0010),
    ("Spotlight", 0x000c_0000_0221),
    ("Dictation", 0x000c_0000_00cf),
    ("Do Not Disturb", 0x0001_0000_009b),
    ("Previous track", 0x000c_0000_00b4),
    ("Play / Pause", 0x000c_0000_00cd),
    ("Next track", 0x000c_0000_00b3),
    ("Mute", 0x000c_0000_00e2),
    ("Volume down", 0x000c_0000_00ea),
    ("Volume up", 0x000c_0000_00e9),
];

pub const OTHER_CONTROLS: [(&str, u64); 7] = [
    ("Brightness down", 0xc00000070),
    ("Brightness up", 0xc0000006f),
    ("Previous track", 0xc000000b6),
    ("Next track", 0xc000000b5),
    ("Launchpad", 0xff0100000004),
    ("Backlight down", 0xff00000009),
    ("Backlight up", 0xff00000008),
];

pub fn control_name(source: u64) -> Option<&'static str> {
    TOP_ROW
        .iter()
        .chain(&OTHER_CONTROLS)
        .find(|(_, key)| *key == source)
        .map(|(name, _)| *name)
}

impl Config {
    pub fn set_top_row_key(&mut self, from: u64, target: Option<u64>) {
        if control_name(from).is_none() || target.is_some_and(|key| !valid_usage(key)) {
            return;
        }
        self.top_row_mappings.retain(|m| m.from != from);
        if let Some(to) = target.filter(|&key| key != from) {
            self.top_row_mappings.push(KeyMapping { from, to });
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            modifiers: Modifiers::default(),
            trigger: "CapsLock".into(),
            suppress_native_behavior: true,
            f_key_mappings: Vec::new(),
            top_row_mappings: Vec::new(),
            start_at_login: false,
            menu_bar_icon: MenuBarIcon::Default,
            template_icon: true,
        }
    }
}

pub fn path() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config/hokus/config.toml")
}

pub fn load() -> Result<Config, String> {
    load_from(&path())
}

fn load_from(path: &Path) -> Result<Config, String> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(format!("could not read {}: {error}", path.display())),
    };
    let mut config: Config = toml::from_str(&contents)
        .map_err(|error| format!("could not parse {}: {error}", path.display()))?;
    if trigger_keycode(&config.trigger).is_none() {
        return Err(format!(
            "Unsupported trigger '{}' in {}",
            config.trigger,
            path.display()
        ));
    }
    for (legacy, mappings) in [
        (true, &mut config.f_key_mappings),
        (false, &mut config.top_row_mappings),
    ] {
        mappings.sort_by_key(|m| m.from);
        if mappings.windows(2).any(|p| p[0].from == p[1].from) {
            return Err(format!("Duplicate keyboard mapping in {}", path.display()));
        }
        for mapping in mappings.iter() {
            let known = if legacy {
                (0x70000003a..=0x700000045).contains(&mapping.from)
            } else {
                control_name(mapping.from).is_some()
            };
            if !mapping.valid() || !known {
                return Err(format!("Invalid keyboard mapping in {}.", path.display()));
            }
        }
        mappings.retain(|m| m.from != m.to);
    }
    Ok(config)
}

pub fn save(config: &Config) -> std::io::Result<()> {
    save_to(config, &path())
}

fn save_to(config: &Config, path: &Path) -> std::io::Result<()> {
    let contents = toml::to_string_pretty(config).map_err(std::io::Error::other)?;
    write_atomic(path, contents)
}

pub fn write_atomic(path: &Path, contents: String) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().expect("settings path has a parent"))?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, contents)?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(temporary);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{load_from, save_to, Config, MenuBarIcon};
    use std::{fs, path::PathBuf};

    fn test_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "hokus-config-{}-{}.toml",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ))
    }

    #[test]
    fn legacy_shift_and_custom_modifiers_survive_reload() {
        let mut config: Config = toml::from_str("include_shift = true").unwrap();
        let m = &mut config.modifiers;
        assert!(m.include_control && m.include_option && m.include_command && m.include_shift);
        assert!(!m.include_fn);
        m.include_command = false;
        m.include_fn = true;
        let saved = toml::to_string_pretty(&config).unwrap();
        let loaded: Config = toml::from_str(&saved).unwrap();
        assert!(loaded.modifiers.include_fn && !loaded.modifiers.include_command);
    }

    #[test]
    fn legacy_function_keys_stay_separate_from_printed_controls() {
        let path = test_path();
        fs::write(
            &path,
            format!(
                "f_key_mappings = [{{from={}, to={}}}]",
                0x70000003au64, 0x700000029u64
            ),
        )
        .unwrap();
        let mut config = load_from(&path).unwrap();
        assert!(config.top_row_mappings.is_empty());
        config.set_top_row_key(0xff00000005, Some(0x700000029));
        config.set_top_row_key(0xc000000cd, Some(0xc000000e9));
        config.set_top_row_key(0xff00000005, None);
        save_to(&config, &path).unwrap();
        assert_eq!(
            load_from(&path).unwrap().f_key_mappings[0].from,
            0x70000003a
        );
        assert_eq!(
            load_from(&path).unwrap().top_row_mappings,
            [super::KeyMapping {
                from: 0xc000000cd,
                to: 0xc000000e9
            }]
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn menu_icon_keeps_legacy_string_config_format() {
        for (stored, expected) in [
            ("default", MenuBarIcon::Default),
            ("⌨️", MenuBarIcon::Emoji("⌨️".into())),
            ("symbol:keyboard", MenuBarIcon::SfSymbol("keyboard".into())),
            (
                "file:/tmp/icon.png",
                MenuBarIcon::CustomImage("/tmp/icon.png".into()),
            ),
        ] {
            let encoded = toml::Value::String(stored.into()).to_string();
            let config: super::Config =
                toml::from_str(&format!("menu_bar_icon = {encoded}")).unwrap();
            assert_eq!(config.menu_bar_icon, expected);
            let config = Config {
                menu_bar_icon: MenuBarIcon::Emoji(stored.into()),
                ..config
            };
            let saved = toml::to_string(&config).unwrap();
            assert_eq!(
                toml::from_str::<Config>(&saved).unwrap().menu_bar_icon,
                config.menu_bar_icon
            );
        }
    }

    #[test]
    fn rejects_unknown_triggers_and_duplicate_sources() {
        let path = test_path();
        for input in ["trigger = 'Keycode-invalid'", "trigger = 'Keycode-999'", "trigger = 'Broken'",
            "top_row_mappings = [{from=0xc000000cd,to=0x700000004},{from=0xc000000cd,to=0x700000005}]"] {
            fs::write(&path, input).unwrap();
            assert!(load_from(&path).is_err());
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn missing_config_uses_defaults_but_malformed_config_is_preserved() {
        let path = test_path();
        let _ = fs::remove_file(&path);
        assert_eq!(
            load_from(&path).unwrap().menu_bar_icon,
            MenuBarIcon::Default
        );

        fs::write(&path, "enabled = [").unwrap();
        assert!(load_from(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "enabled = [");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn save_replaces_config_with_complete_toml() {
        let path = test_path();
        let config = Config::default();
        save_to(&config, &path).unwrap();
        assert_eq!(
            load_from(&path).unwrap().menu_bar_icon,
            MenuBarIcon::Default
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_invalid_hid_usages_in_saved_config() {
        let path = test_path();
        fs::write(&path, "f_key_mappings = [{ from = 1, to = 4294967296 }]").unwrap();
        assert!(load_from(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
