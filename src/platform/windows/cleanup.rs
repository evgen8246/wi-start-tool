use std::fs;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanOutcome {
    pub deleted_bytes: u64,
    pub deleted_files: u64,
    pub skipped_entries: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupTarget {
    pub path: PathBuf,
    pub filename_prefix: Option<&'static str>,
}

pub fn is_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

pub fn is_within_root(canon_root: &Path, candidate: &Path) -> bool {
    let Ok(canon_cand) = fs::canonicalize(candidate) else {
        return false;
    };
    canon_cand.starts_with(canon_root)
}

fn matches_prefix(path: &Path, prefix: Option<&str>) -> bool {
    let Some(prefix) = prefix else {
        return true;
    };
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().starts_with(prefix))
}

pub fn estimate_dir(root: &Path, filename_prefix: Option<&str>) -> u64 {
    let Ok(root_meta) = fs::symlink_metadata(root) else {
        return 0;
    };
    if is_reparse_point(&root_meta) || !root_meta.is_dir() {
        return 0;
    }
    let Ok(canon_root) = fs::canonicalize(root) else {
        return 0;
    };
    estimate_inner(&canon_root, root, filename_prefix)
}

fn estimate_inner(canon_root: &Path, dir: &Path, filename_prefix: Option<&str>) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_reparse_point(&meta) || !is_within_root(canon_root, &path) {
            continue;
        }
        if meta.is_dir() {
            total = total.saturating_add(estimate_inner(canon_root, &path, filename_prefix));
        } else if meta.is_file() && matches_prefix(&path, filename_prefix) {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// Safely deletes matching files strictly within `root`, skipping locked files and reparse points.
pub fn clean_dir(root: &Path, filename_prefix: Option<&str>) -> Result<CleanOutcome, String> {
    let root_meta = match fs::symlink_metadata(root) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CleanOutcome {
                deleted_bytes: 0,
                deleted_files: 0,
                skipped_entries: 0,
            });
        }
        Err(e) => return Err(format!("cannot inspect {}: {e}", root.display())),
    };
    if is_reparse_point(&root_meta) {
        return Err(format!("refusing reparse point root: {}", root.display()));
    }
    if !root_meta.is_dir() {
        return Err(format!("cleanup root is not a directory: {}", root.display()));
    }
    let canon_root = fs::canonicalize(root)
        .map_err(|e| format!("cannot canonicalize {}: {e}", root.display()))?;

    let mut outcome = CleanOutcome {
        deleted_bytes: 0,
        deleted_files: 0,
        skipped_entries: 0,
    };
    clean_inner(&canon_root, root, filename_prefix, &mut outcome, true);
    Ok(outcome)
}

fn clean_inner(
    canon_root: &Path,
    dir: &Path,
    filename_prefix: Option<&str>,
    outcome: &mut CleanOutcome,
    is_root: bool,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        outcome.skipped_entries += 1;
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            outcome.skipped_entries += 1;
            continue;
        };
        if is_reparse_point(&meta) || !is_within_root(canon_root, &path) {
            outcome.skipped_entries += 1;
            continue;
        }
        if meta.is_dir() {
            clean_inner(canon_root, &path, filename_prefix, outcome, false);
        } else if meta.is_file() && matches_prefix(&path, filename_prefix) {
            let len = meta.len();
            match fs::remove_file(&path) {
                Ok(()) => {
                    outcome.deleted_bytes = outcome.deleted_bytes.saturating_add(len);
                    outcome.deleted_files += 1;
                }
                Err(_) => {
                    outcome.skipped_entries += 1;
                }
            }
        }
    }
    if !is_root {
        let _ = fs::remove_dir(dir);
    }
}

pub fn targets_for_handler(handler: &str) -> Vec<CleanupTarget> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let program_data = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));

    match handler {
        "cleanup_delivery_optimization" => vec![CleanupTarget {
            path: system_root.join(
                r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache",
            ),
            filename_prefix: None,
        }],
        "cleanup_thumbnails" => local_app_data
            .map(|d| {
                vec![CleanupTarget {
                    path: d.join(r"Microsoft\Windows\Explorer"),
                    filename_prefix: Some("thumbcache_"),
                }]
            })
            .unwrap_or_default(),
        "cleanup_directx_shaders" => local_app_data
            .map(|d| {
                vec![CleanupTarget {
                    path: d.join("D3DSCache"),
                    filename_prefix: None,
                }]
            })
            .unwrap_or_default(),
        "cleanup_user_temp" => vec![CleanupTarget {
            path: std::env::temp_dir(),
            filename_prefix: None,
        }],
        "cleanup_windows_temp" => vec![CleanupTarget {
            path: system_root.join("Temp"),
            filename_prefix: None,
        }],
        "cleanup_crash_dumps_logs" => {
            let mut list = vec![
                CleanupTarget {
                    path: program_data.join(r"Microsoft\Windows\WER\ReportArchive"),
                    filename_prefix: None,
                },
                CleanupTarget {
                    path: program_data.join(r"Microsoft\Windows\WER\ReportQueue"),
                    filename_prefix: None,
                },
                CleanupTarget {
                    path: system_root.join("Minidump"),
                    filename_prefix: None,
                },
            ];
            if let Some(d) = local_app_data {
                list.push(CleanupTarget {
                    path: d.join("CrashDumps"),
                    filename_prefix: None,
                });
            }
            list
        }
        _ => Vec::new(),
    }
}

pub fn estimate_handler(handler: &str) -> Option<u64> {
    let targets = targets_for_handler(handler);
    if targets.is_empty() {
        return None;
    }
    Some(
        targets
            .iter()
            .fold(0u64, |acc, t| acc.saturating_add(estimate_dir(&t.path, t.filename_prefix))),
    )
}

pub fn run_dir_cleanup(handler: &str) -> Result<CleanOutcome, String> {
    let targets = targets_for_handler(handler);
    if targets.is_empty() {
        return Err(format!("no cleanup targets configured for '{handler}'"));
    }
    let mut total = CleanOutcome {
        deleted_bytes: 0,
        deleted_files: 0,
        skipped_entries: 0,
    };
    for t in targets {
        let part = clean_dir(&t.path, t.filename_prefix)?;
        total.deleted_bytes = total.deleted_bytes.saturating_add(part.deleted_bytes);
        total.deleted_files += part.deleted_files;
        total.skipped_entries += part.skipped_entries;
    }
    Ok(total)
}

/// Parses `DISM /Online /Cleanup-Image /AnalyzeComponentStore` output (EN/RU).
/// Returns Ok(true) if cleanup is recommended, Ok(false) if not needed, Err if status unknown.
pub fn parse_dism_cleanup_recommended(output: &str) -> Result<bool, String> {
    let lower = output.to_lowercase();
    for line in lower.lines() {
        if line.contains("component store cleanup recommended")
            || line.contains("рекомендуется очистка хранилища компонентов")
        {
            if line.contains(": yes") || line.contains(": да") {
                return Ok(true);
            }
            if line.contains(": no") || line.contains(": нет") {
                return Ok(false);
            }
        }
    }
    Err("could not determine rollback impact from DISM AnalyzeComponentStore output".to_string())
}

pub fn check_update_remnants_applicability(is_elevated: bool) -> Result<Option<String>, String> {
    if !is_elevated {
        return Ok(Some(
            "DISM AnalyzeComponentStore requires administrator privileges to verify rollback impact"
                .to_string(),
        ));
    }
    let output = std::process::Command::new("dism.exe")
        .args(["/English", "/Online", "/Cleanup-Image", "/AnalyzeComponentStore"])
        .output()
        .map_err(|e| format!("failed to run dism.exe: {e}"))?;
    if !output.status.success() {
        return Ok(Some(format!(
            "cannot verify rollback impact (DISM exit code {:?})",
            output.status.code()
        )));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    match parse_dism_cleanup_recommended(&text) {
        Ok(true) => Ok(None),
        Ok(false) => Ok(Some("component store cleanup not recommended by DISM".to_string())),
        Err(reason) => Ok(Some(reason)),
    }
}

pub fn run_update_remnants_cleanup() -> Result<(), String> {
    // Never pass /ResetBase (keeps rollback safety for installed updates per v1 policy).
    let output = std::process::Command::new("dism.exe")
        .args(["/Online", "/Cleanup-Image", "/StartComponentCleanup"])
        .output()
        .map_err(|e| format!("failed to run dism.exe: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "DISM StartComponentCleanup failed with exit code {:?}",
            output.status.code()
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub fn volume_free_bytes(path: &Path) -> Result<(String, u64), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let root = path
        .to_string_lossy()
        .chars()
        .take(3)
        .collect::<String>();
    let root_str = if root.len() >= 2 && root.as_bytes()[1] == b':' {
        format!("{}\\", &root[..2])
    } else {
        r"C:\".to_string()
    };
    let root_w: Vec<u16> = root_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut free_available = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(root_w.as_ptr()),
            Some(&mut free_available),
            None,
            None,
        )
    }
    .map_err(|e| format!("GetDiskFreeSpaceExW({root_str}) failed: {e}"))?;
    Ok((root_str, free_available))
}

#[cfg(not(windows))]
pub fn volume_free_bytes(_path: &Path) -> Result<(String, u64), String> {
    Err("volume_free_bytes is only supported on Windows".to_string())
}
