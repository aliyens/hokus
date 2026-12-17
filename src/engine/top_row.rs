use crate::config::{control_name, TOP_ROW};
use std::process::Command;

#[derive(Default, Debug, Clone)]
pub struct Layout {
    pub controls: Vec<(&'static str, u64)>,
    pub fallback: bool,
    pub unsupported: bool,
    pub standard_keys: bool,
}

impl Layout {
    pub fn detect() -> Self {
        let registry = Command::new("/usr/sbin/ioreg")
            .args(["-r", "-k", "FnFunctionUsageMap", "-d", "1", "-l"])
            .output()
            .ok()
            .filter(|o| o.status.success());
        let mut layout = Self::parse(&String::from_utf8_lossy(
            registry.as_ref().map_or(&[], |o| o.stdout.as_slice()),
        ));
        layout.standard_keys = Command::new("/usr/bin/defaults")
            .args(["read", "-g", "com.apple.keyboard.fnState"])
            .output()
            .is_ok_and(|o| {
                matches!(
                    String::from_utf8_lossy(&o.stdout).trim(),
                    "1" | "true" | "YES"
                )
            });
        layout
    }

    fn parse(output: &str) -> Self {
        let mut layout = Self::default();
        for value in output
            .lines()
            .filter_map(|line| line.split_once("\"FnFunctionUsageMap\" = ").map(|(_, v)| v))
        {
            let mut fields = value
                .trim_matches('"')
                .split(',')
                .map(|s| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok());
            while let Some(source) = fields.next() {
                let (Some(0x7003a..=0x70045), Some(Some(action))) = (source, fields.next()) else {
                    layout.unsupported = true;
                    continue;
                };
                let key = ((action as u64 >> 16) << 32) | (action as u64 & 0xffff);
                if let Some(name) = control_name(key) {
                    if !layout.controls.contains(&(name, key)) {
                        layout.controls.push((name, key));
                    }
                } else {
                    layout.unsupported = true;
                }
            }
        }
        if layout.controls.is_empty() && !layout.unsupported {
            layout.fallback = true;
            layout.controls.extend(TOP_ROW);
        }
        layout
    }
}

#[test]
fn maps_reported_actions_without_guessing_unknown_keys() {
    let layout =
        Layout::parse("\"FnFunctionUsageMap\" = \"0x0007003a,0x000c00cd,0x0007003b,0x000cffff\"");
    assert_eq!(layout.controls, [("Play / Pause", 0xc000000cd)]);
    assert!(layout.unsupported && !layout.fallback);
    assert!(Layout::parse("").fallback);
}
