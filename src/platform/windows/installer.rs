use std::collections::HashSet;
use std::io::Read;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExeFramework {
    InnoSetup,
    Nsis,
    WixBurn,
}

impl ExeFramework {
    pub fn label(self) -> &'static str {
        match self {
            ExeFramework::InnoSetup => "Inno Setup",
            ExeFramework::Nsis => "NSIS",
            ExeFramework::WixBurn => "WiX Burn",
        }
    }

    pub fn silent_args(self) -> &'static [&'static str] {
        match self {
            ExeFramework::InnoSetup => &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
            ExeFramework::Nsis => &["/S"],
            ExeFramework::WixBurn => &["/quiet", "/norestart"],
        }
    }
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Detects known Windows installer frameworks by embedded binary markers.
pub fn detect_exe_framework_from_bytes(bytes: &[u8]) -> Option<ExeFramework> {
    if contains_subslice(bytes, b"Inno Setup Setup Data")
        || contains_subslice(bytes, b"Inno Setup Messages")
    {
        return Some(ExeFramework::InnoSetup);
    }
    if contains_subslice(bytes, b"NullsoftInst") {
        return Some(ExeFramework::Nsis);
    }
    if contains_subslice(bytes, b".wixburn") || contains_subslice(bytes, b"WixBundle") {
        return Some(ExeFramework::WixBurn);
    }
    None
}

/// Streams a local EXE file in bounded chunks to detect its installer engine.
pub fn detect_exe_framework(path: &Path) -> Option<ExeFramework> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut overlap: Vec<u8> = Vec::with_capacity(64);
    let mut window = Vec::with_capacity(buf.len() + 64);
    let mut scanned = 0usize;
    const MAX_SCAN_BYTES: usize = 64 * 1024 * 1024;

    while scanned < MAX_SCAN_BYTES {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        window.clear();
        window.extend_from_slice(&overlap);
        window.extend_from_slice(&buf[..n]);
        if let Some(fw) = detect_exe_framework_from_bytes(&window) {
            return Some(fw);
        }
        let keep = window.len().min(64);
        overlap.clear();
        overlap.extend_from_slice(&window[window.len() - keep..]);
        scanned += n;
    }
    None
}

/// Resolves safe silent arguments.
/// MSI always uses /qn /norestart.
/// EXE uses explicit user arguments if provided, or auto-detected engine flags (Inno Setup / NSIS / WiX Burn).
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
            if let Some(fw) = detect_exe_framework(path) {
                return Ok((
                    InstallerKind::Exe,
                    fw.silent_args().iter().map(|s| s.to_string()).collect(),
                ));
            }
            Err(
                "unknown silent mode for EXE: engine not recognized (provide explicit silent arguments)".to_string(),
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
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let status = cmd
            .status()
            .map_err(|e| format!("failed to launch installer '{path}': {e}"))?;
        Ok(status.code().unwrap_or(-1))
    }

    fn installed_products(&self) -> Result<HashSet<String>, String> {
        query_installed_products()
    }
}
