use serde::Deserialize;

use crate::core::{
    validate_wua_search, DriverDevice, DriverExecutionContext, DriverInstallOutcome,
    DriverPackageDescriptor, DriverPlanItem, DriverQueueBackend, DriverSource, DriverUpdate,
    HardwareDevice, InstalledDriver,
    RestorePointEvidence, UpdateIdentity, WuaSearchResult,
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
    eula_text: Option<String>,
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
        eula_text: update.eula_text,
        max_download_bytes: update.max_download_bytes,
        reboot_behavior: update.reboot_behavior,
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsUpdateBackend;

#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsDriverQueueBackend;

impl DriverQueueBackend for WindowsDriverQueueBackend {
    fn current_context(&self, needs_wua: bool) -> Result<DriverExecutionContext, String> {
        use crate::core::SystemProbe;
        let system = super::WindowsProbe.detect_system()?;
        let inventory = super::hardware::probe_hardware()?.devices;
        let search = if needs_wua {
            WindowsUpdateBackend.search_driver_updates()
                .map_err(|error| format!("Windows Update recheck failed: {error}"))?
        } else {
            WuaSearchResult { result_code: 2, warnings: Vec::new(), updates: Vec::new() }
        };
        Ok(DriverExecutionContext {
            system,
            inventory,
            search,
        })
    }

    fn verify_source(&self, item: &DriverPlanItem) -> Result<(), String> {
        match &item.source {
            DriverSource::WindowsUpdate if item.manual_package.is_none() => Ok(()),
            DriverSource::Manual => {
                let package = item.manual_package.as_ref().ok_or_else(|| {
                    "manual driver plan has no package descriptor".to_string()
                })?;
                let verified = super::driver_security::WindowsDriverSecurity
                    .verify_signed_package_live(&package.path, &package.expected_publisher)?;
                if !verified.sha256.eq_ignore_ascii_case(&package.sha256) {
                    return Err("manual driver file changed after planning".into());
                }
                Ok(())
            }
            DriverSource::Vendor { .. } => Err("direct vendor package installs are not configured".into()),
            _ => Err("driver source and package descriptor do not match".into()),
        }
    }

    fn create_restore_point(&self, description: &str) -> Result<RestorePointEvidence, String> {
        super::driver_security::WindowsDriverSecurity.create_restore_point(description)
    }

    fn install(&self, item: &DriverPlanItem) -> Result<DriverInstallOutcome, String> {
        match item.source {
            DriverSource::WindowsUpdate => {
                WindowsUpdateBackend.install_driver_update(&item.candidate, &item.targets)
            }
            DriverSource::Manual => install_manual_driver_package(item),
            DriverSource::Vendor { .. } => {
                Err("direct vendor package installs are not configured".into())
            }
        }
    }
}

fn install_manual_driver_package(item: &DriverPlanItem) -> Result<DriverInstallOutcome, String> {
    use crate::core::InstallerBackend;
    use crate::platform::windows::installer::{interpret_exit_code, resolve_silent_args, WindowsInstallerBackend};
    use std::path::Path;
    let package: &DriverPackageDescriptor = item
        .manual_package
        .as_ref()
        .ok_or_else(|| "manual driver plan has no package descriptor".to_string())?;
    let verified = super::driver_security::WindowsDriverSecurity
        .verify_signed_package_live(&package.path, &package.expected_publisher)?;
    if !verified.sha256.eq_ignore_ascii_case(&package.sha256) {
        return Err("manual driver file changed after confirmation".into());
    }
    let (_, args) = resolve_silent_args(Path::new(&package.path), &package.args)?;
    let code = WindowsInstallerBackend.execute(&package.path, &args)?;
    let (installer_succeeded, reboot_required) = interpret_exit_code(code);
    let inventory = super::hardware::probe_hardware()?.devices;
    let after: Vec<_> = item
        .targets
        .iter()
        .filter_map(|target| {
            inventory
                .iter()
                .find(|device| device.instance_id.eq_ignore_ascii_case(&target.instance_id))
                .cloned()
        })
        .collect();
    let targets_verified = item.targets.iter().all(|target| {
        after.iter().any(|device| {
            device.instance_id.eq_ignore_ascii_case(&target.instance_id)
                && device.status.as_deref().is_some_and(|status| status.eq_ignore_ascii_case("OK"))
                && device.problem_code.unwrap_or(0) == 0
                && device.installed_driver.is_some()
                && device.installed_driver != target.installed_driver
        })
    });
    let succeeded = installer_succeeded && targets_verified;
    Ok(DriverInstallOutcome {
        succeeded,
        target_driver_version: None,
        file_sha256: vec![verified.sha256],
        hresult: Some(code),
        reboot_required,
        reason: (!succeeded).then(|| if !installer_succeeded {
            format!("vendor installer exited with code {code}")
        } else {
            "installer completed, but PnP did not confirm a changed healthy driver".into()
        }),
        after,
    })
}

pub trait WuaCommandRunner {
    fn run(&self, script: &str) -> Result<String, String>;
}

struct PowerShellRunner;

impl WuaCommandRunner for PowerShellRunner {
    fn run(&self, script: &str) -> Result<String, String> {
        let output = std::process::Command::new("powershell.exe")
            .env_remove("PSModulePath")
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

    pub fn install_driver_update(
        &self,
        candidate: &DriverUpdate,
        targets: &[HardwareDevice],
    ) -> Result<DriverInstallOutcome, String> {
        self.install_driver_update_with(&PowerShellRunner, candidate, targets)
    }

    pub fn install_driver_update_with(
        &self,
        runner: &dyn WuaCommandRunner,
        candidate: &DriverUpdate,
        targets: &[HardwareDevice],
    ) -> Result<DriverInstallOutcome, String> {
        if !is_update_id(&candidate.identity.update_id) || candidate.identity.revision == 0 {
            return Err("invalid Windows Update identity".into());
        }
        if targets.is_empty() || update_contains_firmware(candidate) {
            return Err("empty target list or firmware update is not installable".into());
        }
        let target_json = serde_json::to_string(
            &targets
                .iter()
                .map(|target| target.instance_id.clone())
                .collect::<Vec<_>>(),
        )
        .map_err(|error| format!("failed to encode target devices: {error}"))?;
        let target_json = target_json.replace('\'', "''");
        let expected_eula = candidate
            .eula_text
            .as_deref()
            .unwrap_or("")
            .replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference='Stop'; $wantedId='{}'; $wantedRevision={}; $targets=@('{}' | ConvertFrom-Json); $expectedEula='{}'; \
             function Has-Firmware($u) {{ foreach ($e in $u.WindowsDriverUpdateEntries) {{ if ([string]$e.DriverClass -eq 'Firmware' -or [string]$e.DriverHardwareID -like 'UEFI\\RES_*') {{ return $true }} }}; foreach ($c in $u.BundledUpdates) {{ if (Has-Firmware $c) {{ return $true }} }}; return $false }}; \
             function Get-Manifest($u) {{ if ($u.BundledUpdates.Count -gt 0) {{ foreach ($c in $u.BundledUpdates) {{ Get-Manifest $c }}; return }}; if (-not $u.IsDownloaded) {{ throw 'A leaf update is missing from the WUA cache.' }}; $copies=@(); foreach ($n in 1..2) {{ $dir=Join-Path ([IO.Path]::GetTempPath()) ('wi-wua-' + [guid]::NewGuid()); $null=New-Item -ItemType Directory -Path $dir; try {{ $null=$u.CopyFromCache($dir,$false); $files=@(Get-ChildItem -LiteralPath $dir -Recurse -Force -File | Sort-Object FullName); if ($files.Count -eq 0) {{ throw 'CopyFromCache returned no files.' }}; Assert-DriverCatalog $dir $files; $manifest=@(foreach ($f in $files) {{ [ordered]@{{ id=[string]$u.Identity.UpdateID; revision=[int]$u.Identity.RevisionNumber; path=$f.FullName.Substring($dir.Length+1); bytes=[long]$f.Length; driver_version=if ($f.Extension -ieq '.inf') {{ Get-InfDriverVersion $f.FullName }} else {{ $null }}; is_inf=($f.Extension -ieq '.inf'); sha256=(Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash }} }}); $copies += ,$manifest }} finally {{ Remove-Item -LiteralPath $dir -Recurse -Force }} }}; $left=ConvertTo-Json -InputObject @($copies[0]) -Depth 8 -Compress; $right=ConvertTo-Json -InputObject @($copies[1]) -Depth 8 -Compress; if ($left -cne $right) {{ throw 'Repeated WUA cache exports differ.' }}; $copies[0] }}; \
             $session=New-Object -ComObject Microsoft.Update.Session; $searcher=$session.CreateUpdateSearcher(); $searcher.ServerSelection=2; $searcher.Online=$true; $found=$searcher.Search(\"IsInstalled=0 and Type='Driver'\"); $matches=@(foreach ($u in $found.Updates) {{ if ([string]$u.Identity.UpdateID -ieq $wantedId -and [int]$u.Identity.RevisionNumber -eq $wantedRevision) {{ $u }} }}); if ($matches.Count -ne 1) {{ throw 'The confirmed update revision is no longer uniquely applicable.' }}; $update=$matches[0]; if (Has-Firmware $update) {{ throw 'Firmware updates are blocked.' }}; if (-not $update.EulaAccepted) {{ if ([string]::IsNullOrWhiteSpace($expectedEula) -or [string]$update.EulaText -cne $expectedEula) {{ throw 'The confirmed update licence changed or is unavailable.' }}; $update.AcceptEula() }}; if (-not $update.IsDownloaded) {{ $downloadSet=New-Object -ComObject Microsoft.Update.UpdateColl; $null=$downloadSet.Add($update); $downloader=$session.CreateUpdateDownloader(); $downloader.Updates=$downloadSet; $downloadResult=$downloader.Download(); if ([int]$downloadResult.ResultCode -ne 2) {{ throw ('WUA download failed with result ' + [int]$downloadResult.ResultCode) }} }}; $manifest=@(Get-Manifest $update); $hashes=@($manifest | ForEach-Object {{ $_.sha256 }}); $infs=@($manifest | Where-Object {{ $_.is_inf }}); $versions=@($infs | ForEach-Object {{ $_.driver_version }} | Select-Object -Unique); $targetVersion=if ($infs.Count -gt 0 -and $versions.Count -eq 1 -and @($infs | Where-Object {{ [string]::IsNullOrWhiteSpace($_.driver_version) }}).Count -eq 0 -and $versions[0] -match '^[0-9]+[.][0-9]+[.][0-9]+[.][0-9]+$') {{ $versions[0] }} else {{ $null }}; $set=New-Object -ComObject Microsoft.Update.UpdateColl; $null=$set.Add($update); $installer=$session.CreateUpdateInstaller(); $installer.Updates=$set; $result=$installer.Install(); $item=$result.GetUpdateResult(0); $hresult=[int]$item.HResult; $after=@(foreach ($id in $targets) {{ $d=Get-CimInstance Win32_PnPSignedDriver | Where-Object {{ [string]$_.DeviceID -ieq [string]$id }} | Select-Object -First 1; $p=@(Get-CimInstance Win32_PnPEntity -ErrorAction SilentlyContinue | Where-Object {{ $_.Present -and [string]$_.PNPDeviceID -ieq [string]$id }}); if ($d) {{ [ordered]@{{ instance_id=[string]$d.DeviceID; status=if ($p.Count -eq 1) {{ $p[0].Status }} else {{ $null }}; problem_code=if ($p.Count -eq 1) {{ $p[0].ConfigManagerErrorCode }} else {{ $null }}; provider=[string]$d.DriverProviderName; version=[string]$d.DriverVersion; date=if ($d.DriverDate) {{ ([datetime]$d.DriverDate).ToString('yyyy-MM-dd') }} else {{ '' }}; inf_name=[string]$d.InfName; manufacturer=[string]$d.Manufacturer }} }} }}); [ordered]@{{ result_code=[int]$result.ResultCode; hresult=$hresult; reboot_required=([bool]$result.RebootRequired -or [bool]$item.RebootRequired); file_sha256=$hashes; target_driver_version=$targetVersion; after=$after }} | ConvertTo-Json -Depth 12 -Compress",
            candidate.identity.update_id, candidate.identity.revision, target_json, expected_eula
        );
        let script = format!("{}\n{}", include_str!("catalog_verify.ps1"), script);
        let raw = runner.run(&script)?;
        parse_wua_install_json(&raw, targets)
    }
}

fn is_update_id(value: &str) -> bool {
    let parts: Vec<_> = value.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .into_iter()
            .zip(parts)
            .all(|(size, part)| part.len() == size && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn update_contains_firmware(update: &DriverUpdate) -> bool {
    update.firmware_class
        || update.devices.iter().any(|device| {
            device.class.eq_ignore_ascii_case("firmware")
                || device
                    .hardware_ids
                    .iter()
                    .any(|id| id.starts_with("UEFI\\RES_") || id.starts_with("ACPI\\MSFT0200"))
        })
        || update.components.iter().any(update_contains_firmware)
}

#[derive(Deserialize)]
struct RawWuaInstall {
    #[serde(default)]
    result_code: i32,
    #[serde(default)]
    hresult: Option<i32>,
    #[serde(default)]
    reboot_required: bool,
    #[serde(default)]
    file_sha256: Vec<String>,
    #[serde(default)]
    target_driver_version: Option<String>,
    #[serde(default)]
    after: Vec<RawInstalledDriver>,
}

#[derive(Deserialize)]
struct RawInstalledDriver {
    instance_id: String,
    status: Option<String>,
    problem_code: Option<u32>,
    provider: String,
    version: String,
    date: String,
    inf_name: String,
    manufacturer: String,
}

pub fn parse_wua_install_json(
    raw: &str,
    targets: &[HardwareDevice],
) -> Result<DriverInstallOutcome, String> {
    let result: RawWuaInstall = serde_json::from_str(raw.trim())
        .map_err(|error| format!("invalid WUA install response: {error}"))?;
    if result.file_sha256.is_empty()
        || result
            .file_sha256
            .iter()
            .any(|hash| hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("WUA returned no verified package hashes".into());
    }
    let mut after = Vec::new();
    for installed in result.after {
        let Some(mut target) = targets
            .iter()
            .find(|target| {
                target
                    .instance_id
                    .eq_ignore_ascii_case(&installed.instance_id)
            })
            .cloned()
        else {
            return Err("WUA returned an unrequested target device".into());
        };
        target.status = installed.status;
        target.problem_code = installed.problem_code;
        target.installed_driver = Some(InstalledDriver {
            provider: installed.provider,
            version: installed.version,
            date: installed.date,
            inf_name: installed.inf_name,
            manufacturer: installed.manufacturer,
        });
        after.push(target);
    }
    let all_targets_verified = !targets.is_empty() && targets.iter().all(|target| {
        let mut matches = after.iter().filter(|device| {
            device.instance_id.eq_ignore_ascii_case(&target.instance_id)
        });
        matches.next().is_some_and(|device| {
            device.status.as_deref().is_some_and(|status| status.eq_ignore_ascii_case("OK"))
                && device.problem_code == Some(0)
                && device.installed_driver.as_ref().is_some_and(|driver| {
                    !driver.version.trim().is_empty()
                        && result.target_driver_version.as_deref()
                            .filter(|v| crate::core::valid_driver_version(v))
                            .is_none_or(|v| v == driver.version)
                        && target.installed_driver.as_ref()
                        .is_none_or(|previous| previous.version != driver.version)
                })
        }) && matches.next().is_none()
    });
    let succeeded = result.result_code == 2 && result.hresult == Some(0) && all_targets_verified;
    Ok(DriverInstallOutcome {
        succeeded,
        file_sha256: result
            .file_sha256
            .into_iter()
            .map(|hash| hash.to_ascii_uppercase())
            .collect(),
        target_driver_version: result.target_driver_version.filter(|v| crate::core::valid_driver_version(v)),
        hresult: result.hresult,
        reboot_required: result.reboot_required,
        reason: (!succeeded).then(|| {
            if result.result_code != 2 {
                format!("WUA install returned result code {}", result.result_code)
            } else if result.hresult != Some(0) {
                format!("WUA item HRESULT was {:?}", result.hresult)
            } else {
                "the post-install PnP state could not be verified for every target".into()
            }
        }),
        after,
    })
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
        hardware_ids = @(if ($_.DriverHardwareID) { [string]$_.DriverHardwareID })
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
      0 { 'never' }
      1 { 'required' }
      2 { 'may_request' }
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
    eula_text = AsString $update.EulaText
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

    #[cfg(windows)]
    #[test]
    fn inf_driver_version_requires_one_version_directive() {
        let script = format!(
            "{}\n{}",
            include_str!("catalog_verify.ps1"),
            r#"
$ErrorActionPreference='Stop'
$path = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString() + '.inf')
try {
    [IO.File]::WriteAllText($path, "[Version]`nDriverVer=01/02/2026,2.3.4.5`n[Other]`nDriverVer=01/02/2026,9.9.9.9")
    if ((Get-InfDriverVersion $path) -ne '2.3.4.5') { throw 'Version missing' }
    [IO.File]::WriteAllText($path, "[Version]`nDriverVer=01/02/2026,2.3.4.5`nDriverVer=01/02/2026,9.9.9.9")
    if (Get-InfDriverVersion $path) { throw 'Ambiguous version accepted' }
    'ok'
} finally { Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue }
"#
        );
        assert_eq!(PowerShellRunner.run(&script).unwrap().trim(), "ok");
    }

    #[cfg(windows)]
    #[test]
    fn catalog_verifier_compiles_and_rejects_empty_export() {
        let script = format!(
            "$ErrorActionPreference='Stop';\n{}\ntry {{ Assert-DriverCatalog '.' @(); throw 'Unexpected success' }} catch {{ if ($_.Exception.Message -ne 'Driver export lacks INF or catalog') {{ throw }}; 'rejected' }}",
            include_str!("catalog_verify.ps1")
        );
        assert_eq!(PowerShellRunner.run(&script).unwrap().trim(), "rejected");
    }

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

    fn target() -> HardwareDevice {
        HardwareDevice {
            instance_id: "PCI\\GPU\\A".into(),
            name: "Adapter".into(),
            class: "Display".into(),
            manufacturer: "Vendor".into(),
            hardware_ids: vec!["PCI\\VEN_1234".into()],
            compatible_ids: Vec::new(),
            status: Some("Error".into()),
            problem_code: Some(28),
            installed_driver: None,
        }
    }

    #[test]
    fn parses_wua_install_hashes_hresult_reboot_and_post_install_state() {
        let target = target();
        let raw = format!(
            r#"{{"result_code":2,"hresult":0,"reboot_required":true,"file_sha256":["{}"],"after":[{{"instance_id":"PCI\\GPU\\A","provider":"Vendor","version":"2.4","date":"2026-03-01","inf_name":"oem42.inf","manufacturer":"Vendor","status":"OK","problem_code":0}}]}}"#,
            "a".repeat(64)
        );
        let outcome = parse_wua_install_json(&raw, &[target.clone()]).unwrap();
        let wrong_target = raw.replace(
            r#""result_code":2"#,
            r#""result_code":2,"target_driver_version":"9.0.0.0""#,
        );
        assert!(!parse_wua_install_json(&wrong_target, &[target.clone()]).unwrap().succeeded);
        for invalid in [
            raw.replace(r#""hresult":0"#, r#""hresult":-2147467259"#),
            raw.replace(r#""problem_code":0"#, r#""problem_code":28"#),
            raw.replace(r#""status":"OK"#, r#""status":"Error"#),
            raw.replace(r#""version":"2.4"#, r#""version":""#),
        ] {
            assert!(!parse_wua_install_json(&invalid, &[target.clone()]).unwrap().succeeded);
        }
        let mut unchanged = target.clone();
        unchanged.installed_driver = outcome.after[0].installed_driver.clone();
        assert!(!parse_wua_install_json(&raw, &[unchanged]).unwrap().succeeded);
        assert!(outcome.succeeded);
        assert!(outcome.reboot_required);
        assert_eq!(outcome.file_sha256, ["A".repeat(64)]);
        assert_eq!(outcome.after[0].problem_code, Some(0));
        assert_eq!(
            outcome.after[0].installed_driver.as_ref().unwrap().version,
            "2.4"
        );
        assert!(parse_wua_install_json(
            r#"{"result_code":2,"file_sha256":[],"after":[]}"#,
            &[target]
        )
        .is_err());
    }

    #[test]
    fn wua_install_is_bound_to_exact_revision_and_checks_package_before_install() {
        let target = target();
        let candidate = DriverUpdate {
            identity: UpdateIdentity {
                update_id: "11111111-2222-3333-4444-555555555555".into(),
                revision: 4,
            },
            title: "Vendor display driver".into(),
            devices: Vec::new(),
            components: Vec::new(),
            firmware_class: false,
            downloaded: false,
            eula_accepted: false,
            eula_text: Some("terms 'accepted'".into()),
            max_download_bytes: Some(512),
            reboot_behavior: None,
        };
        let raw = format!(
            r#"{{"result_code":2,"hresult":0,"reboot_required":false,"file_sha256":["{}"],"after":[{{"instance_id":"PCI\\GPU\\A","provider":"Vendor","version":"2.4","date":"2026-03-01","inf_name":"oem42.inf","manufacturer":"Vendor","status":"OK","problem_code":0}}]}}"#,
            "a".repeat(64)
        );
        let runner = FixtureRunner {
            result: Ok(raw),
            script: std::sync::Mutex::new(String::new()),
        };
        WindowsUpdateBackend
            .install_driver_update_with(&runner, &candidate, &[target])
            .unwrap();
        let script = runner.script.lock().unwrap();
        #[cfg(windows)]
        {
            let path = std::env::temp_dir().join(format!(
                "wi-wua-parse-{}.ps1", std::process::id()
            ));
            std::fs::write(&path, script.as_bytes()).unwrap();
            let quoted = path.to_string_lossy().replace('\'', "''");
            let parsed = PowerShellRunner.run(&format!(
                "$tokens=$null; $errors=$null; $null=[System.Management.Automation.Language.Parser]::ParseFile('{quoted}',[ref]$tokens,[ref]$errors); if ($errors.Count) {{ throw ($errors | Out-String) }}; 'ok'"
            ));
            let _ = std::fs::remove_file(&path);
            assert_eq!(parsed.unwrap().trim(), "ok");
        }
        assert!(script.contains(&candidate.identity.update_id));
        assert!(script.contains("RevisionNumber"));
        assert!(script.contains("CopyFromCache"));
        assert!(script.contains("Get-AuthenticodeSignature"));
        assert!(script.contains("CryptCATAdminCalcHashFromFileHandle2"));
        assert!(script.contains("CryptCATGetMemberInfo"));
        assert!(script.find("Assert-DriverCatalog $dir $files").unwrap()
            < script.find("CreateUpdateInstaller").unwrap());
        assert!(script.contains("CreateUpdateInstaller"));
        assert!(script.contains("EulaAccepted"));
        assert!(script.contains("terms ''accepted''"));
    }
}
