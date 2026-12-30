use serde::Deserialize;

use crate::core::{
    validate_wua_search, DriverDevice, DriverUpdate, UpdateIdentity, WuaSearchResult,
};

#[derive(Default, Deserialize)]
struct RawWuaSearch {
    #[serde(default)]
    result_code: i32,
    #[serde(default)]
    warnings: Vec<String>,
    #[serde(default)]
    updates: Vec<RawUpdate>,
}

#[derive(Default, Deserialize)]
struct RawIdentity {
    #[serde(default)]
    update_id: String,
    #[serde(default)]
    revision: u32,
}

#[derive(Default, Deserialize)]
struct RawDriverDevice {
    #[serde(default)]
    instance_id: String,
    #[serde(default)]
    hardware_ids: Vec<String>,
    #[serde(default)]
    class: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    inf_name: String,
    #[serde(default)]
    problem_code: Option<u32>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Default, Deserialize)]
struct RawUpdate {
    #[serde(default)]
    identity: RawIdentity,
    #[serde(default)]
    title: String,
    #[serde(default)]
    devices: Vec<RawDriverDevice>,
    #[serde(default)]
    components: Vec<RawUpdate>,
    #[serde(default)]
    firmware_class: bool,
    #[serde(default)]
    downloaded: bool,
    #[serde(default)]
    eula_accepted: bool,
    #[serde(default)]
    max_download_bytes: Option<u64>,
    #[serde(default)]
    reboot_behavior: Option<String>,
}

pub fn parse_wua_search_json(raw: &str) -> Result<WuaSearchResult, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty Windows Update search output".to_string());
    }
    let parsed: RawWuaSearch = serde_json::from_str(trimmed)
        .map_err(|error| format!("invalid Windows Update search JSON: {error}"))?;
    let result = WuaSearchResult {
        result_code: parsed.result_code,
        warnings: parsed.warnings,
        updates: parsed.updates.into_iter().map(convert_update).collect(),
    };
    validate_wua_search(&result)?;
    Ok(result)
}

fn convert_update(update: RawUpdate) -> DriverUpdate {
    DriverUpdate {
        identity: UpdateIdentity {
            update_id: update.identity.update_id,
            revision: update.identity.revision,
        },
        title: update.title,
        devices: update
            .devices
            .into_iter()
            .map(|device| DriverDevice {
                instance_id: device.instance_id,
                hardware_ids: device.hardware_ids,
                class: device.class,
                model: device.model,
                provider: device.provider,
                version: device.version,
                date: device.date,
                inf_name: device.inf_name,
                problem_code: device.problem_code,
                status: device.status,
            })
            .collect(),
        components: update.components.into_iter().map(convert_update).collect(),
        firmware_class: update.firmware_class,
        downloaded: update.downloaded,
        eula_accepted: update.eula_accepted,
        max_download_bytes: update.max_download_bytes,
        reboot_behavior: update.reboot_behavior,
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsUpdateBackend;

pub trait WuaCommandRunner {
    fn run(&self, script: &str) -> Result<String, String>;
}

struct PowerShellRunner;

impl WuaCommandRunner for PowerShellRunner {
    fn run(&self, script: &str) -> Result<String, String> {
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .map_err(|error| format!("failed to run Windows Update search: {error}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Windows Update search failed: {}", stderr.trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl WindowsUpdateBackend {
    pub fn search_driver_updates(&self) -> Result<WuaSearchResult, String> {
        self.search_driver_updates_with(&PowerShellRunner)
    }

    pub fn search_driver_updates_with(
        &self,
        runner: &dyn WuaCommandRunner,
    ) -> Result<WuaSearchResult, String> {
        let stdout = runner.run(WUA_SEARCH_SCRIPT)?;
        parse_wua_search_json(&stdout)
    }
}

const WUA_SEARCH_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
function AsString($value) { if ($null -eq $value) { '' } else { [string]$value } }
function AsDate($value) { if ($value -is [datetime]) { $value.ToString('yyyy-MM-dd') } else { '' } }
function Get-DriverEntries($update) {
  try {
    return @($update.WindowsDriverUpdateEntries | ForEach-Object {
      [ordered]@{
        instance_id = ''
        hardware_ids = if ($_.DriverHardwareID) { @([string]$_.DriverHardwareID) } else { @() }
        class = AsString $_.DriverClass
        model = AsString $_.DriverModel
        provider = AsString $_.DriverProvider
        version = ''
        date = AsDate $_.DriverVerDate
        inf_name = ''
        problem_code = $null
        status = $null
      }
    })
  } catch { return @() }
}
function Convert-Update($update) {
  $devices = @(Get-DriverEntries $update)
  $firmware = @($devices | Where-Object {
    $_.class -eq 'Firmware' -or @($_.hardware_ids | Where-Object { $_ -like 'UEFI\RES_*' -or $_ -like 'ACPI\MSFT0200*' }).Count -gt 0
  }).Count -gt 0
  $children = @()
  try { $children = @($update.BundledUpdates | ForEach-Object { Convert-Update $_ }) } catch { }
  $reboot = $null
  try {
    $reboot = switch ([int]$update.InstallationBehavior.RebootBehavior) {
      0 { 'may_request' }
      1 { 'required' }
      2 { 'user_input' }
      default { $null }
    }
  } catch { }
  [ordered]@{
    identity = [ordered]@{ update_id = [string]$update.Identity.UpdateID; revision = [uint32]$update.Identity.RevisionNumber }
    title = AsString $update.Title
    devices = $devices
    components = $children
    firmware_class = $firmware
    downloaded = [bool]$update.IsDownloaded
    eula_accepted = [bool]$update.EulaAccepted
    max_download_bytes = [uint64]$update.MaxDownloadSize
    reboot_behavior = $reboot
  }
}
$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
$searcher.ServerSelection = 2
$searcher.Online = $true
$criteria = "IsInstalled=0 and Type='Driver'"
$result = $searcher.Search($criteria)
$warnings = @(foreach ($warning in $result.Warnings) { AsString $warning.Message })
$updates = @(foreach ($update in $result.Updates) { Convert-Update $update })
[ordered]@{ result_code = [int]$result.ResultCode; warnings = $warnings; updates = $updates } |
  ConvertTo-Json -Depth 20 -Compress
"#;

#[cfg(test)]
mod tests {
    use super::*;

    struct FixtureRunner {
        result: Result<String, String>,
        script: std::sync::Mutex<String>,
    }

    impl WuaCommandRunner for FixtureRunner {
        fn run(&self, script: &str) -> Result<String, String> {
            *self.script.lock().unwrap() = script.to_string();
            self.result.clone()
        }
    }

    #[test]
    fn parses_complete_search_with_driver_details_and_nested_bundle() {
        let raw = r#"{
            "result_code": 2,
            "warnings": [],
            "updates": [{
                "identity": {"update_id":"11111111-2222-3333-4444-555555555555","revision":4},
                "title":"Vendor Display Driver",
                "devices":[{"instance_id":"","hardware_ids":["PCI\\VEN_1234"],"class":"Display","model":"Adapter","provider":"Vendor","version":"2.1","date":"2026-01-02","inf_name":"","problem_code":null,"status":null}],
                "components":[{"identity":{"update_id":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee","revision":2},"title":"Driver Component","devices":[],"components":[],"firmware_class":false,"downloaded":false,"eula_accepted":false}],
                "firmware_class":false,
                "downloaded":false,
                "eula_accepted":false,
                "max_download_bytes":1024,
                "reboot_behavior":"required"
            }]
        }"#;
        let result = parse_wua_search_json(raw).unwrap();
        assert_eq!(result.updates[0].identity.revision, 4);
        assert_eq!(result.updates[0].devices[0].model, "Adapter");
        assert_eq!(result.updates[0].components.len(), 1);
        assert_eq!(result.updates[0].max_download_bytes, Some(1024));
    }

    #[test]
    fn rejects_partial_search_and_malformed_output() {
        assert!(parse_wua_search_json(r#"{"result_code":3,"warnings":[],"updates":[]}"#).is_err());
        assert!(
            parse_wua_search_json(r#"{"result_code":2,"warnings":["partial"],"updates":[]}"#)
                .is_err()
        );
        assert!(parse_wua_search_json("not JSON").is_err());
    }

    #[test]
    fn fixture_runner_checks_read_only_public_windows_update_search() {
        let runner = FixtureRunner {
            result: Ok(r#"{"result_code":2,"warnings":[],"updates":[]}"#.to_string()),
            script: std::sync::Mutex::new(String::new()),
        };
        let result = WindowsUpdateBackend
            .search_driver_updates_with(&runner)
            .unwrap();
        assert!(result.updates.is_empty());
        let script = runner.script.lock().unwrap();
        assert!(script.contains("$searcher.ServerSelection = 2"));
        assert!(script.contains("IsInstalled=0 and Type='Driver'"));
        assert!(!script.contains(".Download("));
        assert!(!script.contains(".Install("));
    }
}
