use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::core::{
    is_known_handler, Catalog, DriverLog, DriverPlan, DriverQueueStorage, Plan, RunLog, RunStorage,
    ScanResult, CATALOG_SCHEMA_VERSION, DRIVER_LOG_SCHEMA_VERSION, DRIVER_PLAN_SCHEMA_VERSION,
    PLAN_SCHEMA_VERSION, RUN_LOG_SCHEMA_VERSION, SCAN_SCHEMA_VERSION,
};

pub const EMBEDDED_CATALOG_JSON: &str = include_str!("../../catalog/catalog.json");

pub fn load_embedded_catalog() -> Result<Catalog, String> {
    parse_catalog(EMBEDDED_CATALOG_JSON)
}

pub fn parse_catalog(json: &str) -> Result<Catalog, String> {
    let catalog: Catalog =
        serde_json::from_str(json).map_err(|e| format!("invalid catalog JSON: {e}"))?;
    check_schema("catalog", catalog.schema_version, CATALOG_SCHEMA_VERSION)?;

    let mut ids = HashSet::new();
    for action in &catalog.actions {
        if action.id.trim().is_empty() || action.title.trim().is_empty() {
            return Err("catalog action has empty id or title".to_string());
        }
        if !ids.insert(action.id.as_str()) {
            return Err(format!("duplicate catalog action id '{}'", action.id));
        }
        if !is_known_handler(&action.handler) {
            return Err(format!(
                "catalog action '{}' references unknown handler '{}'",
                action.id, action.handler
            ));
        }
    }
    Ok(catalog)
}

pub fn parse_scan_result(json: &str) -> Result<ScanResult, String> {
    let result: ScanResult =
        serde_json::from_str(json).map_err(|e| format!("invalid scan JSON: {e}"))?;
    check_schema("scan_result", result.schema_version, SCAN_SCHEMA_VERSION)?;
    Ok(result)
}

pub fn parse_plan(json: &str) -> Result<Plan, String> {
    let plan: Plan = serde_json::from_str(json).map_err(|e| format!("invalid plan JSON: {e}"))?;
    check_schema("plan", plan.schema_version, PLAN_SCHEMA_VERSION)?;
    Ok(plan)
}

pub fn parse_run_log(json: &str) -> Result<RunLog, String> {
    let log: RunLog = serde_json::from_str(json).map_err(|e| format!("invalid run_log JSON: {e}"))?;
    check_schema("run_log", log.schema_version, RUN_LOG_SCHEMA_VERSION)?;
    Ok(log)
}

pub fn parse_driver_plan(json: &str) -> Result<DriverPlan, String> {
    let plan: DriverPlan =
        serde_json::from_str(json).map_err(|e| format!("invalid driver plan JSON: {e}"))?;
    check_schema("driver_plan", plan.schema_version, DRIVER_PLAN_SCHEMA_VERSION)?;
    if plan.plan_id.trim().is_empty() || plan.items.is_empty() {
        return Err("driver plan is missing its ID or items".to_string());
    }
    Ok(plan)
}

pub fn parse_driver_log(json: &str) -> Result<DriverLog, String> {
    let log: DriverLog =
        serde_json::from_str(json).map_err(|e| format!("invalid driver log JSON: {e}"))?;
    check_schema("driver_log", log.schema_version, DRIVER_LOG_SCHEMA_VERSION)?;
    if log.plan_id.trim().is_empty() {
        return Err("driver log is missing its plan ID".to_string());
    }
    Ok(log)
}

fn check_schema(kind: &str, got: u32, expected: u32) -> Result<(), String> {
    if got != expected {
        return Err(format!(
            "unsupported {kind} schema_version {got}, expected {expected}"
        ));
    }
    Ok(())
}

/// Atomic file write: write temp file, sync, then rename over destination.
pub fn write_atomic(path: &Path, content: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("invalid path without parent: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .map_err(|e| format!("failed to create temp file {}: {e}", tmp.display()))?;
    file.write_all(content)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("failed to write temp file {}: {e}", tmp.display()))?;
    drop(file);
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("failed to replace {}: {e}", path.display())
    })
}

pub struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// File-backed storage rooted in the current user's local app data directory.
/// shortcut: relies on Windows default %LOCALAPPDATA% ACLs (current user, SYSTEM, Admins); add explicit SDDL hardening if multi-user shared paths are introduced.
#[derive(Clone)]
pub struct FileStorage {
    root: PathBuf,
}

impl FileStorage {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn default_user_storage() -> Result<Self, String> {
        let base = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| "LOCALAPPDATA environment variable is not set".to_string())?;
        Ok(Self::new(PathBuf::from(base).join("wi-start-tool")))
    }

    pub fn plan_path(&self, plan_id: &str) -> PathBuf {
        self.root.join("plans").join(format!("{plan_id}.json"))
    }

    pub fn log_path(&self, plan_id: &str) -> PathBuf {
        self.root.join("logs").join(format!("{plan_id}.json"))
    }

    pub fn driver_plan_path(&self, plan_id: &str) -> PathBuf {
        self.root
            .join("driver-plans")
            .join(format!("{plan_id}.json"))
    }

    pub fn driver_log_path(&self, plan_id: &str) -> PathBuf {
        self.root
            .join("logs").join("drivers")
            .join(format!("{plan_id}.json"))
    }

    pub fn active_lock_description(&self) -> Result<Option<String>, String> {
        let path = self.root.join("active.lock");
        if !path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("failed to inspect active lock {}: {error}", path.display()))?;
        Ok(Some(text.trim().to_string()))
    }

    pub fn load_plan_file(&self, path: &Path) -> Result<Plan, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read plan {}: {e}", path.display()))?;
        parse_plan(&text)
    }

    pub fn load_log_file(&self, path: &Path) -> Result<RunLog, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read log {}: {e}", path.display()))?;
        parse_run_log(&text)
    }

    pub fn load_driver_plan_file(&self, path: &Path) -> Result<DriverPlan, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read driver plan {}: {e}", path.display()))?;
        parse_driver_plan(&text)
    }

    pub fn load_driver_log_file(&self, path: &Path) -> Result<DriverLog, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read driver log {}: {e}", path.display()))?;
        parse_driver_log(&text)
    }

    pub fn find_interrupted_driver_logs(&self) -> Result<Vec<DriverLog>, String> {
        Ok(self.driver_history()?.into_iter().filter(|l| l.finished_at_unix.is_none()).collect())
    }

    pub fn pending_reboots(&self) -> Result<Vec<DriverLog>, String> {
        Ok(self.driver_history()?.into_iter().filter(|l| l.finished_at_unix.is_some()
            && l.operations.iter().any(|op| op.reboot_required)).collect())
    }

    fn driver_history(&self) -> Result<Vec<DriverLog>, String> {
        let mut logs = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for dir in [self.root.join("logs").join("drivers"), self.root.join("driver-logs")] {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.to_string()),
            };
            for entry in entries {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.extension().and_then(|value| value.to_str()) != Some("json") {
                    continue;
                }
                if let Ok(log) = self.load_driver_log_file(&path) {
                    if path.file_stem().and_then(|value| value.to_str()) == Some(log.plan_id.as_str())
                        && seen.insert(log.plan_id.clone()) {
                        logs.push(log);
                    }
                }
            }
        }
        Ok(logs)
    }

    pub fn latest_applied_log(&self) -> Result<Option<RunLog>, String> {
        let dir = self.root.join("logs");
        if !dir.exists() {
            return Ok(None);
        }
        let mut logs = Vec::new();
        for entry in fs::read_dir(&dir).map_err(|e| format!("read_dir failed: {e}"))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(log) = self.load_log_file(&path) {
                let has_rollbackable = log.operations.iter().any(|op| {
                    op.status == crate::core::OperationStatus::Applied
                        && op.previous_value.is_some()
                });
                if !log.plan_id.ends_with("-rollback") && has_rollbackable {
                    logs.push(log);
                }
            }
        }
        logs.sort_by_key(|l| l.started_at_unix);
        Ok(logs.pop())
    }
}

impl RunStorage for FileStorage {
    fn acquire_lock(&self) -> Result<Box<dyn std::any::Any>, String> {
        fs::create_dir_all(&self.root)
            .map_err(|e| format!("failed to create storage dir {}: {e}", self.root.display()))?;
        let lock_path = self.root.join("active.lock");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .map_err(|_| {
                format!(
                    "another operation is already active (lock file exists: {})",
                    lock_path.display()
                )
            })?;
        let _ = writeln!(file, "pid={}", std::process::id());
        Ok(Box::new(LockGuard(lock_path)))
    }

    fn save_plan(&self, plan: &Plan) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(plan)
            .map_err(|e| format!("failed to serialize plan: {e}"))?;
        write_atomic(&self.plan_path(&plan.plan_id), &json)
    }

    fn save_log(&self, log: &RunLog) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(log)
            .map_err(|e| format!("failed to serialize run log: {e}"))?;
        write_atomic(&self.log_path(&log.plan_id), &json)
    }

    fn find_interrupted_logs(&self) -> Result<Vec<RunLog>, String> {
        let dir = self.root.join("logs");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut interrupted = Vec::new();
        for entry in fs::read_dir(&dir).map_err(|e| format!("read_dir failed: {e}"))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(log) = self.load_log_file(&path) {
                if log.finished_at_unix.is_none() {
                    interrupted.push(log);
                }
            }
        }
        Ok(interrupted)
    }
}

impl DriverQueueStorage for FileStorage {
    fn acquire_driver_lock(&self) -> Result<Box<dyn std::any::Any>, String> {
        <Self as RunStorage>::acquire_lock(self)
    }

    fn ensure_new_driver_run(&self, plan_id: &str) -> Result<(), String> {
        if self.driver_log_path(plan_id).try_exists().map_err(|e| e.to_string())?
            || self.root.join("driver-logs").join(format!("{plan_id}.json")).try_exists().map_err(|e| e.to_string())? {
            return Err("this driver plan already has a journal; create a new plan".into());
        }
        Ok(())
    }

    fn save_driver_plan(&self, plan: &DriverPlan) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(plan)
            .map_err(|e| format!("failed to serialize driver plan: {e}"))?;
        write_atomic(&self.driver_plan_path(&plan.plan_id), &json)
    }

    fn save_driver_log(&self, log: &DriverLog) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(log)
            .map_err(|e| format!("failed to serialize driver log: {e}"))?;
        write_atomic(&self.driver_log_path(&log.plan_id), &json)
    }
}
