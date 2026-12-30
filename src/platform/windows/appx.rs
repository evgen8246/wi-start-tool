use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AppxPackageInfo {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "PackageFullName")]
    pub package_full_name: String,
    #[serde(rename = "PackageFamilyName")]
    pub package_family_name: String,
    #[serde(rename = "NonRemovable", default)]
    pub non_removable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppxInspectResult {
    NotInstalled,
    Ambiguous(usize),
    NonRemovable(String),
    Removable {
        info: AppxPackageInfo,
        note: Option<String>,
    },
}

/// Evaluates exact-name matches strictly for the current user profile.
pub fn evaluate_matches(
    matches: &[AppxPackageInfo],
    data_note: Option<String>,
    dep_note: Option<String>,
) -> AppxInspectResult {
    match matches.len() {
        0 => AppxInspectResult::NotInstalled,
        1 => {
            let info = matches[0].clone();
            if info.non_removable {
                return AppxInspectResult::NonRemovable(info.package_full_name);
            }
            let parts: Vec<String> = [data_note, dep_note].into_iter().flatten().collect();
            let note = if parts.is_empty() {
                None
            } else {
                Some(parts.join("; "))
            };
            AppxInspectResult::Removable { info, note }
        }
        n => AppxInspectResult::Ambiguous(n),
    }
}

pub fn parse_appx_json(raw: &str) -> Result<Vec<AppxPackageInfo>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid AppX JSON array: {e}"))
    } else {
        let one: AppxPackageInfo =
            serde_json::from_str(trimmed).map_err(|e| format!("invalid AppX JSON object: {e}"))?;
        Ok(vec![one])
    }
}

pub fn ps_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn query_current_user_package(exact_name: &str) -> Result<Vec<AppxPackageInfo>, String> {
    let script = format!(
        "Get-AppxPackage -Name {} | Where-Object {{ $_.Name -ceq {} }} | Select-Object Name,PackageFullName,PackageFamilyName,NonRemovable | ConvertTo-Json -Compress",
        ps_single_quote(exact_name),
        ps_single_quote(exact_name)
    );
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("failed to run powershell.exe: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Get-AppxPackage failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_appx_json(&stdout)
}

pub fn remove_current_user_package(package_full_name: &str) -> Result<(), String> {
    let script = format!(
        "Remove-AppxPackage -Package {} -ErrorAction Stop",
        ps_single_quote(package_full_name)
    );
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("failed to run powershell.exe: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Remove-AppxPackage failed: {}", stderr.trim()));
    }
    Ok(())
}

pub fn local_data_note(package_name: &str, package_family_name: &str) -> Option<String> {
    let needs_data_check = matches!(
        package_name,
        "MSTeams"
            | "Microsoft.OutlookForWindows"
            | "Microsoft.MicrosoftOfficeHub"
            | "Microsoft.Copilot"
    );
    if !needs_data_check {
        return None;
    }
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let mut dirs = vec![
        local_app_data
            .join("Packages")
            .join(package_family_name)
            .join("LocalState"),
        local_app_data
            .join("Packages")
            .join(package_family_name)
            .join("LocalCache"),
    ];
    if package_name == "Microsoft.OutlookForWindows" {
        dirs.push(local_app_data.join("Microsoft").join("Olk"));
    }

    let existing: Vec<String> = dirs
        .into_iter()
        .filter(|d| dir_has_entries(d))
        .map(|d| d.display().to_string())
        .collect();
    if existing.is_empty() {
        Some("local data check: no non-empty data folders found".to_string())
    } else {
        Some(format!("local data detected: {}", existing.join(", ")))
    }
}

fn dir_has_entries(path: &Path) -> bool {
    std::fs::read_dir(path)
        .ok()
        .and_then(|mut it| it.next())
        .is_some()
}

pub fn dependency_note(package_name: &str) -> Option<String> {
    match package_name {
        "Microsoft.GamingApp" => Some(
            "preserves Game Bar (Microsoft.XboxGamingOverlay) and Xbox Identity Provider (Microsoft.XboxIdentityProvider)"
                .to_string(),
        ),
        "Microsoft.YourPhone" => Some(
            "check CrossDevice / phone sync dependency before removing Phone Link".to_string(),
        ),
        _ => None,
    }
}

pub fn query_current_user_packages_batch(
    exact_names: &[&str],
) -> Result<Vec<AppxPackageInfo>, String> {
    if exact_names.is_empty() {
        return Ok(Vec::new());
    }
    let list = exact_names
        .iter()
        .map(|n| ps_single_quote(n))
        .collect::<Vec<_>>()
        .join(",");
    let script = format!(
        "$names = @({list}); Get-AppxPackage | Where-Object {{ $names -ccontains $_.Name }} | Select-Object Name,PackageFullName,PackageFamilyName,NonRemovable | ConvertTo-Json -Compress"
    );
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("failed to run powershell.exe: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Get-AppxPackage batch failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_appx_json(&stdout)
}

pub fn evaluate_batch(
    exact_names: &[&str],
    all_packages: &[AppxPackageInfo],
) -> HashMap<String, AppxInspectResult> {
    let mut results = HashMap::with_capacity(exact_names.len());
    for &name in exact_names {
        let matches: Vec<AppxPackageInfo> = all_packages
            .iter()
            .filter(|p| p.name == name)
            .cloned()
            .collect();
        let (data_note, dep_note) = if matches.len() == 1 {
            (
                local_data_note(&matches[0].name, &matches[0].package_family_name),
                dependency_note(&matches[0].name),
            )
        } else {
            (None, None)
        };
        results.insert(name.to_string(), evaluate_matches(&matches, data_note, dep_note));
    }
    results
}

pub fn inspect_packages_batch(
    exact_names: &[&str],
) -> Result<HashMap<String, AppxInspectResult>, String> {
    let all = query_current_user_packages_batch(exact_names)?;
    Ok(evaluate_batch(exact_names, &all))
}

pub fn inspect_package(exact_name: &str) -> Result<AppxInspectResult, String> {
    let matches = query_current_user_package(exact_name)?;
    let (data_note, dep_note) = if matches.len() == 1 {
        (
            local_data_note(&matches[0].name, &matches[0].package_family_name),
            dependency_note(&matches[0].name),
        )
    } else {
        (None, None)
    };
    Ok(evaluate_matches(&matches, data_note, dep_note))
}

pub fn remove_and_verify(exact_name: &str) -> Result<(), String> {
    match inspect_package(exact_name)? {
        AppxInspectResult::NotInstalled => {
            return Err(format!("package '{exact_name}' is not installed"));
        }
        AppxInspectResult::Ambiguous(n) => {
            return Err(format!("ambiguous package match for '{exact_name}' ({n} found)"));
        }
        AppxInspectResult::NonRemovable(full) => {
            return Err(format!("package '{full}' is marked NonRemovable"));
        }
        AppxInspectResult::Removable { info, .. } => {
            remove_current_user_package(&info.package_full_name)?;
        }
    }

    // Re-read current-user packages to verify removal.
    let remaining = query_current_user_package(exact_name)?;
    if !remaining.is_empty() {
        return Err(format!(
            "verification failed: '{exact_name}' still present after Remove-AppxPackage"
        ));
    }
    Ok(())
}
