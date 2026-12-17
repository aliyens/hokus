use crate::config::{Config, KeyMapping, F18};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::PathBuf, process::Command};

const CAPS_LOCK: u64 = 0x7000_00039;

#[derive(Default, Serialize, Deserialize)]
struct Recovery {
    original: Vec<KeyMapping>,
    applied: Vec<KeyMapping>,
}

#[derive(Default)]
pub struct Hidutil {
    owned: Recovery,
}

impl Hidutil {
    pub fn update(&mut self, config: &Config) -> Result<(), String> {
        self.apply(managed_mappings(config))
    }

    pub fn owns_caps(&self) -> bool {
        self.owned
            .applied
            .iter()
            .any(|m| m.from == CAPS_LOCK && m.to == F18)
    }

    fn apply(&mut self, managed: Vec<KeyMapping>) -> Result<(), String> {
        self.apply_with(managed, get_user_mappings, set_user_mappings, save_recovery)
    }

    fn apply_with(
        &mut self,
        managed: Vec<KeyMapping>,
        mut read: impl FnMut() -> Result<Vec<KeyMapping>, String>,
        mut write: impl FnMut(&[KeyMapping]) -> Result<(), String>,
        mut save: impl FnMut(&Recovery) -> Result<(), String>,
    ) -> Result<(), String> {
        if managed.is_empty() && self.owned.applied.is_empty() {
            return Ok(());
        }
        for _ in 0..3 {
            let current = read()?;
            let (next, journal) = self.owned.plan(&current, &managed);
            if next != current {
                // On restore the existing journal already covers every owned key.
                if !managed.is_empty() {
                    save(&journal)?;
                }
                if read()? != current {
                    continue;
                }
                write(&next)?;
                self.owned = journal;
                let actual = read()?;
                if actual != next {
                    self.owned.applied.retain(|m| actual.contains(m));
                    return Err(
                        "Keyboard mappings changed during update. Check other keyboard utilities."
                            .into(),
                    );
                }
            } else {
                self.owned = journal;
            }
            self.owned.applied = managed;
            return if self.owned.applied.is_empty() {
                remove_recovery()
            } else {
                save(&self.owned)
            };
        }
        Err("Keyboard mappings keep changing. No update applied.".into())
    }
}

impl Recovery {
    fn plan(&self, current: &[KeyMapping], managed: &[KeyMapping]) -> (Vec<KeyMapping>, Self) {
        let mut baseline = current.to_vec();
        restore_owned_sources(&mut baseline, &self.applied, &self.original);
        let mut next = baseline.clone();
        replace_sources(&mut next, managed);
        next.sort_by_key(|mapping| mapping.from);
        // Until the write commits, recovery must recognize either side of the transition.
        let mut applied: Vec<_> = self
            .applied
            .iter()
            .filter(|m| current.contains(m))
            .cloned()
            .collect();
        for mapping in managed {
            if !applied.contains(mapping) {
                applied.push(mapping.clone());
            }
        }
        baseline.retain(|m| applied.iter().any(|owned| owned.from == m.from));
        (
            next,
            Self {
                original: baseline,
                applied,
            },
        )
    }
}

fn recovery_path() -> PathBuf {
    crate::config::path().with_file_name("hidutil-recovery.toml")
}

fn save_recovery(recovery: &Recovery) -> Result<(), String> {
    crate::config::write_atomic(
        &recovery_path(),
        toml::to_string(recovery).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn remove_recovery() -> Result<(), String> {
    match fs::remove_file(recovery_path()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

pub fn recover_pending() -> Result<(), String> {
    let path = recovery_path();
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("could not read HID recovery state: {error}")),
    };
    let recovery: Recovery = toml::from_str(&contents)
        .map_err(|error| format!("invalid HID recovery state: {error}"))?;
    Hidutil { owned: recovery }.apply(Vec::new())?;
    remove_recovery()
}

fn restore_owned_sources(
    current: &mut Vec<KeyMapping>,
    applied: &[KeyMapping],
    original: &[KeyMapping],
) {
    for owned in applied {
        let Some(index) = current
            .iter()
            .position(|mapping| mapping.from == owned.from)
        else {
            continue;
        };
        if current[index].to != owned.to {
            continue;
        }
        current.remove(index);
        if let Some(saved) = original.iter().find(|mapping| mapping.from == owned.from) {
            current.push(saved.clone());
        }
    }
}

fn replace_sources(current: &mut Vec<KeyMapping>, replacements: &[KeyMapping]) {
    for replacement in replacements {
        current.retain(|mapping| mapping.from != replacement.from);
        current.push(replacement.clone());
    }
}

fn managed_mappings(config: &Config) -> Vec<KeyMapping> {
    let mut mappings = Vec::new();
    if config.enabled && config.suppress_native_behavior && config.trigger == "CapsLock" {
        mappings.push(KeyMapping {
            from: CAPS_LOCK,
            to: F18,
        });
    }
    if config.enabled {
        mappings.extend(
            config
                .f_key_mappings
                .iter()
                .chain(&config.top_row_mappings)
                .cloned(),
        );
    }
    mappings
}

fn get_user_mappings() -> Result<Vec<KeyMapping>, String> {
    let output = Command::new("hidutil")
        .args(["property", "--get", "UserKeyMapping"])
        .output()
        .map_err(|e| format!("could not run hidutil: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    parse_user_mappings(&String::from_utf8_lossy(&output.stdout))
}

fn parse_user_mappings(output: &str) -> Result<Vec<KeyMapping>, String> {
    let output = output.trim();
    if let Some(value) = output
        .strip_prefix("UserKeyMapping:")
        .or_else(|| output.strip_prefix("UserKeyMapping ="))
    {
        return parse_list(value.trim());
    }
    let (header, mut rows) = output.split_once('\n').ok_or("Missing hidutil results")?;
    if !header.split_whitespace().eq(["RegistryID", "Key", "Value"]) {
        return Err("Unrecognized hidutil output".into());
    }
    let mut common = None;
    while !rows.trim().is_empty() {
        let (id, rest) = rows
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or("Missing registry ID")?;
        if !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid hidutil registry ID".into());
        }
        let value = rest
            .trim_start()
            .strip_prefix("UserKeyMapping")
            .ok_or("Unexpected hidutil key")?
            .trim_start();
        let end = value.find(')').ok_or("Truncated hidutil result")? + 1;
        rows = &value[end..];
        if &value[..end] == "(null)" {
            continue;
        }
        let list = parse_list(&value[..end])?;
        if common.as_ref().is_some_and(|previous| previous != &list) {
            return Err(
                "Devices have different keyboard mappings; refusing a global overwrite".into(),
            );
        }
        common = Some(list);
    }
    Ok(common.unwrap_or_default())
}

fn parse_list(value: &str) -> Result<Vec<KeyMapping>, String> {
    if value == "(null)" {
        return Ok(Vec::new());
    }
    let body = value
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .ok_or("Invalid mapping list")?
        .trim();
    let mut mappings = Vec::new();
    if body.is_empty() {
        return Ok(mappings);
    }
    for record in body.split(',') {
        let fields = record
            .trim()
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .ok_or("Invalid mapping record")?;
        let mut from = None;
        let mut to = None;
        for field in fields.trim().trim_end_matches(';').split(';') {
            let (key, value) = field.split_once('=').ok_or("Malformed mapping field")?;
            let value = value.trim();
            let parsed = match value.strip_prefix("0x") {
                Some(hex) => u64::from_str_radix(hex, 16),
                None => value.parse(),
            }
            .map_err(|_| format!("Invalid HID usage: {value}"))?;
            match key.trim() {
                "HIDKeyboardModifierMappingSrc" if from.is_none() => from = Some(parsed),
                "HIDKeyboardModifierMappingDst" if to.is_none() => to = Some(parsed),
                _ => return Err("Unknown or duplicate mapping field".into()),
            }
        }
        mappings.push(KeyMapping {
            from: from.ok_or("Missing source")?,
            to: to.ok_or("Missing destination")?,
        });
    }
    mappings.sort_by_key(|m| m.from);
    if mappings.windows(2).any(|pair| pair[0].from == pair[1].from) {
        return Err("Duplicate keyboard mapping source".into());
    }
    Ok(mappings)
}

fn set_user_mappings(mappings: &[KeyMapping]) -> Result<(), String> {
    if !mappings.iter().all(KeyMapping::valid) {
        return Err("Invalid HID page or usage; keyboard mappings were not written".into());
    }
    let entries = mappings
        .iter()
        .map(|m| {
            format!(
                r#"{{"HIDKeyboardModifierMappingSrc":{},"HIDKeyboardModifierMappingDst":{}}}"#,
                m.from, m.to
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let payload = format!(r#"{{"UserKeyMapping":[{}]}}"#, entries);
    let output = Command::new("hidutil")
        .args(["property", "--set", &payload])
        .output()
        .map_err(|e| format!("could not run hidutil: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_change_is_merged_and_failed_final_save_keeps_caps_handler() {
        let external = KeyMapping {
            from: 0x700000004,
            to: 0x700000005,
        };
        let managed = managed_mappings(&Config::default());
        let expected = vec![external.clone(), managed[0].clone()];
        let mut reads = [
            vec![],
            vec![external.clone()],
            vec![external.clone()],
            vec![external],
            expected.clone(),
        ]
        .into_iter();
        let mut wrote = false;
        let mut saves = 0;
        let mut hid = Hidutil::default();
        let result = hid.apply_with(
            managed,
            || Ok(reads.next().unwrap()),
            |next| {
                assert!(!wrote);
                assert_eq!(next, expected);
                wrote = true;
                Ok(())
            },
            |_| {
                saves += 1;
                if saves == 3 {
                    Err("disk full".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result, Err("disk full".into()));
        assert!(wrote && hid.owns_caps());
        assert!(reads.next().is_none());
    }

    #[test]
    #[ignore = "Requires a physical keyboard and the running Hokus app"]
    fn physical_hyper() {
        if std::env::var("HOKUS_PHYSICAL").as_deref() != Ok("hyper") {
            return;
        }
        assert!(get_user_mappings().unwrap().contains(&KeyMapping {
            from: CAPS_LOCK,
            to: F18
        }));
        assert!(Command::new("swift")
            .args(["tests/receiver.swift", "hyper"])
            .status()
            .unwrap()
            .success());
    }

    #[test]
    #[ignore = "Temporarily remaps the printed Mute key to F19; quit Hokus first"]
    fn physical_top_row() {
        if std::env::var("HOKUS_PHYSICAL").as_deref() != Ok("mute") {
            return;
        }
        let _lock = crate::acquire_instance_lock().unwrap();
        assert!(
            !recovery_path().try_exists().unwrap(),
            "Recover pending mappings in Hokus first"
        );
        let before = get_user_mappings().unwrap();
        let mapping = KeyMapping {
            from: 0xc000000e2,
            to: 0x70000006e,
        };
        assert!(
            !before.contains(&mapping),
            "Mute is already assigned to F19"
        );
        struct Restore;
        impl Drop for Restore {
            fn drop(&mut self) {
                if let Err(error) = recover_pending() {
                    eprintln!("Restore failed: {error}. Start Hokus to retry.");
                }
            }
        }
        let restore = Restore;
        Hidutil::default().apply(vec![mapping.clone()]).unwrap();
        assert!(get_user_mappings().unwrap().contains(&mapping));
        let received = Command::new("swift")
            .args(["tests/receiver.swift", "mute"])
            .status();
        drop(restore);
        assert_eq!(get_user_mappings().unwrap(), before);
        assert!(!recovery_path().try_exists().unwrap());
        assert!(received.unwrap().success());
    }

    #[test]
    fn top_row_matches_apple_actions_and_leaves_standard_function_keys_alone() {
        let mut config = Config {
            suppress_native_behavior: false,
            ..Config::default()
        };
        for (_, source) in crate::config::TOP_ROW {
            config.set_top_row_key(source, Some(0x700000029));
        }
        let actions: Vec<_> = managed_mappings(&config)
            .iter()
            .map(|m| ((m.from >> 32) << 16) | (m.from & 0xffff))
            .collect();
        assert_eq!(
            actions,
            [
                0xff0005, 0xff0004, 0xff010010, 0xc0221, 0xc00cf, 0x1009b, 0xc00b4, 0xc00cd,
                0xc00b3, 0xc00e2, 0xc00ea, 0xc00e9
            ]
        );
        config.enabled = false;
        assert!(managed_mappings(&config).is_empty());
    }

    #[test]
    #[ignore = "read-only check against the local macOS HID registry"]
    fn reads_live_registry() {
        get_user_mappings().unwrap();
        let layout = crate::engine::top_row::Layout::detect();
        eprintln!("Detected keyboard layout: {layout:?}");
        assert!(!layout.controls.is_empty() || layout.unsupported);
    }

    #[test]
    fn registry_table_and_conflicts() {
        let header =
            "RegistryID  Key                   Value\n10000093a   UserKeyMapping   (null)\n";
        let empty = "1000007c5   UserKeyMapping   (\n)\n";
        let row = "100000802 UserKeyMapping ({ HIDKeyboardModifierMappingDst = 0x70000006D; HIDKeyboardModifierMappingSrc = 0x700000039; })";
        assert!(parse_user_mappings(&format!("{header}{empty}"))
            .unwrap()
            .is_empty());
        let default = managed_mappings(&Config::default());
        assert!(default[0].valid());
        assert_eq!(
            parse_user_mappings(&format!("{header}{row}\n{row}")).unwrap(),
            default
        );
        assert!(parse_user_mappings(&format!("{header}{empty}{row}")).is_err());
        assert!(parse_user_mappings("UserKeyMapping: ({HIDKeyboardModifierMappingSrc=1;},{HIDKeyboardModifierMappingDst=2;})").is_err());
    }

    #[test]
    fn interrupted_transition_keeps_latest_external_mapping() {
        let external = vec![KeyMapping {
            from: CAPS_LOCK,
            to: 0x700000004,
        }];
        let first = managed_mappings(&Config::default());
        let (_, owned) = Recovery::default().plan(&external, &first);
        let next = vec![KeyMapping {
            from: CAPS_LOCK,
            to: 0x700000005,
        }];
        let (_, pending) = owned.plan(&first, &next);
        for mut current in [first, next.clone()] {
            restore_owned_sources(&mut current, &pending.applied, &pending.original);
            assert_eq!(current, external);
        }
        let (_, refreshed) = owned.plan(&next, &owned.applied);
        assert_eq!(refreshed.original, next);
    }

    #[test]
    fn parses_existing_mapping_pairs() {
        let output = "UserKeyMapping: (\n {\n HIDKeyboardModifierMappingSrc = 1;\n HIDKeyboardModifierMappingDst = 2;\n }\n)";
        assert_eq!(parse_user_mappings(output).unwrap().len(), 1);
    }

    #[test]
    fn parses_hex_usages_from_hidutil() {
        let output = "UserKeyMapping: (\n {\n HIDKeyboardModifierMappingSrc = 0x700000039;\n HIDKeyboardModifierMappingDst = 0x70000006D;\n }\n)";
        let parsed = parse_user_mappings(output).unwrap();
        assert_eq!(parsed[0].from, CAPS_LOCK);
        assert_eq!(parsed[0].to, F18);
    }

    #[test]
    fn refuses_incomplete_or_invalid_mapping_pairs() {
        for output in [
            "UserKeyMapping: (\n {\n HIDKeyboardModifierMappingSrc = 1;\n }\n)",
            "UserKeyMapping: (\n {\n HIDKeyboardModifierMappingSrc = nope;\n HIDKeyboardModifierMappingDst = 2;\n }\n)",
        ] {
            assert!(parse_user_mappings(output).is_err());
        }
    }

    #[test]
    fn recovery_journal_round_trips_original_and_applied_mappings() {
        let recovery = Recovery {
            original: vec![KeyMapping { from: 1, to: 2 }],
            applied: vec![KeyMapping { from: 1, to: 3 }],
        };
        let encoded = toml::to_string(&recovery).unwrap();
        let decoded: Recovery = toml::from_str(&encoded).unwrap();
        let mut current = decoded.applied.clone();

        restore_owned_sources(&mut current, &decoded.applied, &decoded.original);

        assert_eq!(current[0].to, 2);
    }

    #[test]
    fn replaces_only_hokus_sources_and_restores_original() {
        let config = Config::default();
        let original = Vec::from([
            KeyMapping {
                from: CAPS_LOCK,
                to: 99,
            },
            KeyMapping { from: 7, to: 8 },
        ]);
        let mut current = original.clone();
        let managed = managed_mappings(&config);
        replace_sources(&mut current, &managed);
        restore_owned_sources(&mut current, &managed, &original);
        assert_eq!(current.len(), 2);
        assert_eq!(original[0].to, 99);
        assert_eq!(
            current
                .iter()
                .find(|mapping| mapping.from == CAPS_LOCK)
                .unwrap()
                .to,
            99
        );
    }
}
