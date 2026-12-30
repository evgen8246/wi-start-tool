use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateIdentity {
    pub update_id: String,
    pub revision: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverDevice {
    pub instance_id: String,
    pub hardware_ids: Vec<String>,
    pub class: String,
    pub model: String,
    pub provider: String,
    pub version: String,
    pub date: String,
    pub inf_name: String,
    pub problem_code: Option<u32>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverUpdate {
    pub identity: UpdateIdentity,
    pub title: String,
    pub devices: Vec<DriverDevice>,
    pub components: Vec<DriverUpdate>,
    pub firmware_class: bool,
    pub downloaded: bool,
    pub eula_accepted: bool,
    pub max_download_bytes: Option<u64>,
    pub reboot_behavior: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WuaSearchResult {
    pub result_code: i32,
    pub warnings: Vec<String>,
    pub updates: Vec<DriverUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheManifestEntry {
    pub identity: UpdateIdentity,
    pub relative_path: String,
    pub bytes: u64,
    pub sha256: String,
    pub catalog_verified: bool,
    pub publisher: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePoint {
    pub sequence: u32,
    pub description: String,
}

pub fn validate_wua_search(result: &WuaSearchResult) -> Result<(), String> {
    if result.result_code != 2 {
        return Err(format!(
            "Windows Update search did not complete successfully (result {})",
            result.result_code
        ));
    }
    if !result.warnings.is_empty() {
        return Err(format!(
            "Windows Update search returned {} warning(s)",
            result.warnings.len()
        ));
    }
    Ok(())
}

pub fn update_contains_firmware(update: &DriverUpdate) -> bool {
    update.firmware_class
        || update.devices.iter().any(|device| {
            device.class.eq_ignore_ascii_case("firmware")
                || device.hardware_ids.iter().any(|id| {
                    let id = id.trim().to_ascii_uppercase();
                    id.starts_with("UEFI\\RES_") || id.starts_with("ACPI\\MSFT0200")
                })
        })
        || update.components.iter().any(update_contains_firmware)
}

pub fn validate_cache_exports(
    expected: &UpdateIdentity,
    first: &[CacheManifestEntry],
    second: &[CacheManifestEntry],
) -> Result<(), String> {
    if first.is_empty() || second.is_empty() {
        return Err("cached update export is empty".to_string());
    }
    for (name, manifest) in [("first", first), ("second", second)] {
        let mut paths = HashSet::new();
        for file in manifest {
            if &file.identity != expected {
                return Err(format!(
                    "{name} export contains a different update revision"
                ));
            }
            if file.relative_path.trim().is_empty() || !paths.insert(&file.relative_path) {
                return Err(format!("{name} export has an empty or duplicate file path"));
            }
            if file.bytes == 0 || !is_sha256(&file.sha256) {
                return Err(format!("{name} export has invalid file size or SHA-256"));
            }
            if !file.catalog_verified {
                return Err(format!(
                    "{name} export contains a file not verified against its catalog"
                ));
            }
        }
    }
    let to_key = |files: &[CacheManifestEntry]| {
        let mut keys: Vec<_> = files
            .iter()
            .map(|file| {
                (
                    file.identity.update_id.clone(),
                    file.identity.revision,
                    file.relative_path.clone(),
                    file.bytes,
                    file.sha256.to_ascii_uppercase(),
                )
            })
            .collect();
        keys.sort();
        keys
    };
    if to_key(first) != to_key(second) {
        return Err("cached update exports differ".to_string());
    }
    Ok(())
}

pub fn validate_new_restore_point(
    previous_sequences: &[u32],
    current: &[RestorePoint],
    expected_description: &str,
) -> Result<u32, String> {
    let matches: Vec<_> = current
        .iter()
        .filter(|point| {
            point.sequence > 0
                && !previous_sequences.contains(&point.sequence)
                && point.description == expected_description
        })
        .collect();
    match matches.as_slice() {
        [point] => Ok(point.sequence),
        [] => Err("no new restore point for this run was observed".to_string()),
        _ => Err("more than one new restore point matched this run".to_string()),
    }
}

pub fn validate_installer_signature(
    signature_valid: bool,
    actual_publisher: Option<&str>,
    expected_publisher: &str,
) -> Result<(), String> {
    if !signature_valid {
        return Err("installer signature is missing or invalid".to_string());
    }
    let Some(actual) = actual_publisher else {
        return Err("installer signature has no publisher".to_string());
    };
    if !actual
        .trim()
        .eq_ignore_ascii_case(expected_publisher.trim())
    {
        return Err("installer publisher does not match the expected vendor".to_string());
    }
    Ok(())
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(revision: u32) -> UpdateIdentity {
        UpdateIdentity {
            update_id: "8f70f430-1d89-4fd0-bbef-630d6a80ed05".to_string(),
            revision,
        }
    }

    fn file(revision: u32, path: &str, hash: &str) -> CacheManifestEntry {
        CacheManifestEntry {
            identity: identity(revision),
            relative_path: path.to_string(),
            bytes: 42,
            sha256: hash.to_string(),
            catalog_verified: true,
            publisher: Some("Microsoft Windows Hardware Compatibility Publisher".to_string()),
        }
    }

    #[test]
    fn wua_search_requires_complete_success_without_warnings() {
        let result = WuaSearchResult {
            result_code: 2,
            warnings: Vec::new(),
            updates: Vec::new(),
        };
        assert!(validate_wua_search(&result).is_ok());
        assert!(validate_wua_search(&WuaSearchResult {
            result_code: 3,
            ..result.clone()
        })
        .is_err());
        assert!(validate_wua_search(&WuaSearchResult {
            warnings: vec!["partial search".into()],
            ..result
        })
        .is_err());
    }

    #[test]
    fn firmware_is_detected_in_nested_update_components() {
        let update = DriverUpdate {
            identity: identity(1),
            title: "Optional device bundle".into(),
            devices: Vec::new(),
            components: vec![DriverUpdate {
                identity: identity(2),
                title: "System Firmware".into(),
                devices: vec![DriverDevice {
                    instance_id: "UEFI\\RES_1234".into(),
                    hardware_ids: vec!["UEFI\\RES_1234".into()],
                    class: "System".into(),
                    model: "Firmware".into(),
                    provider: "Microsoft".into(),
                    version: "1".into(),
                    date: String::new(),
                    inf_name: String::new(),
                    problem_code: None,
                    status: None,
                }],
                components: Vec::new(),
                firmware_class: false,
                downloaded: false,
                eula_accepted: false,
                max_download_bytes: None,
                reboot_behavior: None,
            }],
            firmware_class: false,
            downloaded: false,
            eula_accepted: false,
            max_download_bytes: None,
            reboot_behavior: None,
        };
        assert!(update_contains_firmware(&update));
    }

    #[test]
    fn cache_export_requires_same_revision_files_and_catalog_evidence() {
        let first = vec![file(4, "driver.cat", &"a".repeat(64))];
        let second = vec![file(4, "driver.cat", &"A".repeat(64))];
        assert!(validate_cache_exports(&identity(4), &first, &second).is_ok());
        assert!(validate_cache_exports(&identity(5), &first, &second).is_err());
        assert!(validate_cache_exports(
            &identity(4),
            &first,
            &[file(4, "driver.cat", &"b".repeat(64))]
        )
        .is_err());
        let mut unverified = second;
        unverified[0].catalog_verified = false;
        assert!(validate_cache_exports(&identity(4), &first, &unverified).is_err());
    }

    #[test]
    fn restore_point_must_be_new_and_unique_for_this_run() {
        assert_eq!(
            validate_new_restore_point(
                &[3],
                &[
                    RestorePoint {
                        sequence: 3,
                        description: "previous".into(),
                    },
                    RestorePoint {
                        sequence: 4,
                        description: "wi-9-run".into(),
                    },
                ],
                "wi-9-run"
            )
            .unwrap(),
            4
        );
        assert!(validate_new_restore_point(
            &[4],
            &[RestorePoint {
                sequence: 4,
                description: "wi-9-run".into(),
            }],
            "wi-9-run"
        )
        .is_err());
    }

    #[test]
    fn installer_requires_valid_signature_and_expected_publisher() {
        assert!(validate_installer_signature(true, Some("AMD Inc."), "amd inc.").is_ok());
        assert!(validate_installer_signature(false, Some("AMD Inc."), "AMD Inc.").is_err());
        assert!(validate_installer_signature(true, Some("Unknown"), "AMD Inc.").is_err());
        assert!(validate_installer_signature(true, None, "AMD Inc.").is_err());
    }
}
