use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::core::InstallerBackend;
use crate::platform::windows::appx::ps_single_quote;

pub struct WindowsInstallerBackend;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallerKind {
    Msi,
    Exe,
}

pub fn detect_kind(path: &Path) -> Result<InstallerKind, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("msi") => Ok(InstallerKind::Msi),
        Some("exe") => Ok(InstallerKind::Exe),
        _ => Err(format!(
            "unsupported installer extension for '{}' (expected .msi or .exe)",
            path.display()
        )),
    }
}

/// Resolves safe silent arguments.
/// MSI always uses /qn /norestart.
/// EXE requires explicit user arguments unless the exact installer is recognized.
pub fn resolve_silent_args(
    path: &Path,
    user_args: &[String],
) -> Result<(InstallerKind, Vec<String>), String> {
    let kind = detect_kind(path)?;
    match kind {
        InstallerKind::Msi => {
            let mut args = vec![
                "/i".to_string(),
                path.to_string_lossy().to_string(),
                "/qn".to_string(),
                "/norestart".to_string(),
            ];
            args.extend(user_args.iter().cloned());
            Ok((InstallerKind::Msi, args))
        }
        InstallerKind::Exe => {
            if !user_args.is_empty() {
                return Ok((InstallerKind::Exe, user_args.to_vec()));
            }
            Err(
                "unknown silent mode for EXE: provide explicit silent arguments".to_string(),
            )
        }
    }
}

/// Interprets process exit code as (succeeded, reboot_required).
pub fn interpret_exit_code(exit_code: i32) -> (bool, bool) {
    match exit_code {
        0 => (true, false),
        3010 => (true, true),  // ERROR_SUCCESS_REBOOT_REQUIRED
        1641 => (true, true),  // ERROR_SUCCESS_REBOOT_INITIATED
        _ => (false, false),
    }
}

fn system_msiexec() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("msiexec.exe")
}

/// Lists registered product DisplayNames across standard HKLM/HKCU Uninstall keys.
pub fn query_installed_products() -> Result<HashSet<String>, String> {
    let script = "$paths = @('HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*'); $names = Get-ItemProperty -Path $paths -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName } | ForEach-Object { $_.DisplayName.Trim() } | Sort-Object -Unique; if ($names) { $names | ConvertTo-Json -Compress } else { '[]' }";
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| format!("failed to query Uninstall registry keys: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Uninstall query failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(HashSet::new());
    }
    if trimmed.starts_with('[') {
        let vec: Vec<String> =
            serde_json::from_str(trimmed).map_err(|e| format!("invalid Uninstall JSON: {e}"))?;
        Ok(vec.into_iter().collect())
    } else {
        let one: String =
            serde_json::from_str(trimmed).map_err(|e| format!("invalid Uninstall JSON: {e}"))?;
        Ok([one].into_iter().collect())
    }
}

/// Triggers an immediate system reboot via system `shutdown.exe` (call only after explicit user confirmation).
pub fn request_system_reboot() -> Result<(), String> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let status = Command::new(root.join("System32").join("shutdown.exe"))
        .args(["/r", "/t", "0"])
        .status()
        .map_err(|e| format!("failed to launch shutdown.exe: {e}"))?;
    if !status.success() {
        return Err(format!("shutdown.exe exited with code {:?}", status.code()));
    }
    Ok(())
}

impl InstallerBackend for WindowsInstallerBackend {
    fn inspect_file(&self, path: &str) -> Result<(String, Option<String>), String> {
        let p = Path::new(path);
        if !p.is_file() {
            return Err(format!("installer file not found: {path}"));
        }
        let quoted = ps_single_quote(path);
        let script = format!(
            "$h = (Get-FileHash -LiteralPath {quoted} -Algorithm SHA256).Hash; $sig = Get-AuthenticodeSignature -LiteralPath {quoted}; $pub = if ($sig.Status -eq 'Valid' -and $sig.SignerCertificate) {{ $sig.SignerCertificate.Subject }} else {{ '' }}; Write-Output \"$h|$pub\""
        );
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map_err(|e| format!("failed to inspect installer file: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("failed to hash/inspect '{path}': {}", stderr.trim()));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = stdout.trim();
        let Some((hash, pub_str)) = line.split_once('|') else {
            return Err(format!("unexpected file inspection output: '{line}'"));
        };
        if hash.len() != 64 {
            return Err(format!("invalid SHA-256 hash '{hash}'"));
        }
        let publisher = if pub_str.trim().is_empty() {
            None
        } else {
            Some(pub_str.trim().to_string())
        };
        Ok((hash.to_ascii_lowercase(), publisher))
    }

    fn execute(&self, path: &str, args: &[String]) -> Result<i32, String> {
        let p = Path::new(path);
        let kind = detect_kind(p)?;
        let mut cmd = match kind {
            InstallerKind::Msi => Command::new(system_msiexec()),
            InstallerKind::Exe => Command::new(p),
        };
        cmd.args(args);
        let status = cmd
            .status()
            .map_err(|e| format!("failed to launch installer '{path}': {e}"))?;
        Ok(status.code().unwrap_or(-1))
    }

    fn installed_products(&self) -> Result<HashSet<String>, String> {
        query_installed_products()
    }
}
