use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::model::{
    is_known_handler, Action, ActionCategory, ActionScan, Catalog, OperationResult,
    OperationStatus, Plan, PlanItem, RegSnapshot, Reversibility, RunLog, ScanResult, SystemInfo,
    PLAN_SCHEMA_VERSION, RUN_LOG_SCHEMA_VERSION, SCAN_SCHEMA_VERSION,
};

pub trait SystemProbe {
    fn detect_system(&self) -> Result<SystemInfo, String>;
}

pub trait StateBackend: SystemProbe {
    fn read_state(&self, action: &Action) -> Result<RegSnapshot, String>;
    fn apply_action(&self, action: &Action) -> Result<RegSnapshot, String>;
    fn restore_state(&self, action: &Action, target: &RegSnapshot) -> Result<RegSnapshot, String>;
    fn check_policy_conflict(&self, _action: &Action) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn check_cleanup_applicability(&self, _action: &Action) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn estimate_cleanup_bytes(&self, _action: &Action) -> Result<Option<u64>, String> {
        Ok(None)
    }
    fn volume_free_space(&self, _action: &Action) -> Result<Option<(String, u64)>, String> {
        Ok(None)
    }
    fn inspect_app_removal(&self, _action: &Action) -> Result<(bool, String, Option<String>), String> {
        Ok((
            false,
            "unknown".to_string(),
            Some("app check not implemented".to_string()),
        ))
    }
    fn inspect_app_removals(
        &self,
        actions: &[&Action],
    ) -> Result<HashMap<String, (bool, String, Option<String>)>, String> {
        let mut out = HashMap::with_capacity(actions.len());
        for action in actions {
            out.insert(action.id.clone(), self.inspect_app_removal(action)?);
        }
        Ok(out)
    }
}

pub trait RunStorage {
    fn acquire_lock(&self) -> Result<Box<dyn std::any::Any>, String>;
    fn save_plan(&self, plan: &Plan) -> Result<(), String>;
    fn save_log(&self, log: &RunLog) -> Result<(), String>;
    fn find_interrupted_logs(&self) -> Result<Vec<RunLog>, String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirmations {
    pub plan_confirmed: bool,
    pub irreversible_confirmed: bool,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn generate_plan_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("plan-{nanos}-{}", std::process::id())
}

fn action_map(catalog: &Catalog) -> HashMap<&str, &Action> {
    catalog.actions.iter().map(|a| (a.id.as_str(), a)).collect()
}

/// Read-only scan bound to the detected OS build and current user SID.
pub fn run_scan(backend: &dyn StateBackend, catalog: &Catalog) -> Result<ScanResult, String> {
    let system = backend.detect_system()?;
    let target_ok = system.is_supported_v1_target();
    let app_actions: Vec<&Action> = if target_ok {
        catalog
            .actions
            .iter()
            .filter(|a| a.category == ActionCategory::AppRemoval && is_known_handler(&a.handler))
            .collect()
    } else {
        Vec::new()
    };
    let batch_app_results = if app_actions.is_empty() {
        Ok(HashMap::new())
    } else {
        backend.inspect_app_removals(&app_actions)
    };

    let actions = catalog
        .actions
        .iter()
        .map(|action| {
            if !target_ok {
                return ActionScan {
                    action_id: action.id.clone(),
                    applicable: false,
                    current_state: "unknown".to_string(),
                    skip_reason: Some(format!(
                        "unsupported target: {} {} {} ({})",
                        system.os_name,
                        system.edition_id,
                        system.architecture,
                        system.full_build()
                    )),
                    estimated_bytes: None,
                };
            }
            if !is_known_handler(&action.handler) {
                return ActionScan {
                    action_id: action.id.clone(),
                    applicable: false,
                    current_state: "unknown".to_string(),
                    skip_reason: Some(format!("unknown handler '{}'", action.handler)),
                    estimated_bytes: None,
                };
            }
            if action.category == ActionCategory::AppRemoval {
                return match &batch_app_results {
                    Ok(map) => match map.get(&action.id) {
                        Some((applicable, state, note)) => ActionScan {
                            action_id: action.id.clone(),
                            applicable: *applicable,
                            current_state: state.clone(),
                            skip_reason: note.clone(),
                            estimated_bytes: None,
                        },
                        None => ActionScan {
                            action_id: action.id.clone(),
                            applicable: false,
                            current_state: "error".to_string(),
                            skip_reason: Some("missing batched app inspection result".to_string()),
                            estimated_bytes: None,
                        },
                    },
                    Err(err) => ActionScan {
                        action_id: action.id.clone(),
                        applicable: false,
                        current_state: "error".to_string(),
                        skip_reason: Some(err.clone()),
                        estimated_bytes: None,
                    },
                };
            }
            if action.category == ActionCategory::Cleanup {
                match backend.check_cleanup_applicability(action) {
                    Ok(Some(reason)) => {
                        return ActionScan {
                            action_id: action.id.clone(),
                            applicable: false,
                            current_state: "unavailable".to_string(),
                            skip_reason: Some(reason),
                            estimated_bytes: None,
                        };
                    }
                    Ok(None) => {}
                    Err(err) => {
                        return ActionScan {
                            action_id: action.id.clone(),
                            applicable: false,
                            current_state: "error".to_string(),
                            skip_reason: Some(err),
                            estimated_bytes: None,
                        };
                    }
                }
                let estimated_bytes = backend.estimate_cleanup_bytes(action).ok().flatten();
                return ActionScan {
                    action_id: action.id.clone(),
                    applicable: true,
                    current_state: "ready".to_string(),
                    skip_reason: None,
                    estimated_bytes,
                };
            }
            match backend.check_policy_conflict(action) {
                Ok(Some(reason)) => {
                    return ActionScan {
                        action_id: action.id.clone(),
                        applicable: false,
                        current_state: "managed by policy".to_string(),
                        skip_reason: Some(format!("policy conflict: {reason}")),
                        estimated_bytes: None,
                    };
                }
                Ok(None) => {}
                Err(err) => {
                    return ActionScan {
                        action_id: action.id.clone(),
                        applicable: false,
                        current_state: "error".to_string(),
                        skip_reason: Some(format!("policy check failed: {err}")),
                        estimated_bytes: None,
                    };
                }
            }
            match backend.read_state(action) {
                Ok(snapshot) => ActionScan {
                    action_id: action.id.clone(),
                    applicable: true,
                    current_state: snapshot.describe(),
                    skip_reason: None,
                    estimated_bytes: None,
                },
                Err(err) => ActionScan {
                    action_id: action.id.clone(),
                    applicable: false,
                    current_state: "error".to_string(),
                    skip_reason: Some(err),
                    estimated_bytes: None,
                },
            }
        })
        .collect();

    Ok(ScanResult {
        schema_version: SCAN_SCHEMA_VERSION,
        catalog_version: catalog.catalog_version,
        system,
        actions,
    })
}

pub fn build_plan(
    backend: &dyn StateBackend,
    catalog: &Catalog,
    selected_ids: &[String],
) -> Result<Plan, String> {
    if selected_ids.is_empty() {
        return Err("no actions selected for plan".to_string());
    }

    // Planning needs fresh state only for the selected actions. In particular,
    // unrelated cleanup actions can invoke a lengthy DISM analysis.
    let selected: HashSet<&str> = selected_ids.iter().map(String::as_str).collect();
    let mut selected_catalog = catalog.clone();
    selected_catalog
        .actions
        .retain(|action| selected.contains(action.id.as_str()));
    let scan = run_scan(backend, &selected_catalog)?;
    let actions = action_map(catalog);
    let scan_map: HashMap<&str, &ActionScan> = scan
        .actions
        .iter()
        .map(|s| (s.action_id.as_str(), s))
        .collect();

    let mut seen = HashSet::new();
    let mut items = Vec::with_capacity(selected_ids.len());
    for (idx, id) in selected_ids.iter().enumerate() {
        if !seen.insert(id.as_str()) {
            return Err(format!("duplicate action ID '{id}' in selection"));
        }
        let action = actions
            .get(id.as_str())
            .ok_or_else(|| format!("unknown action ID '{id}'"))?;
        let action_scan = scan_map
            .get(id.as_str())
            .ok_or_else(|| format!("missing scan state for '{id}'"))?;
        if !action_scan.applicable {
            let reason = action_scan
                .skip_reason
                .as_deref()
                .unwrap_or("not applicable");
            return Err(format!("action '{id}' is not applicable: {reason}"));
        }

        items.push(PlanItem {
            action_id: action.id.clone(),
            order: idx as u32,
            observed_state: action_scan.current_state.clone(),
            requires_admin: action.requires_admin,
            reversibility: action.reversibility.clone(),
            installer_path: None,
            installer_sha256: None,
            publisher: None,
            args: Vec::new(),
            requires_reboot_before: false,
        });
    }

    Ok(Plan {
        schema_version: PLAN_SCHEMA_VERSION,
        catalog_version: catalog.catalog_version,
        plan_id: generate_plan_id(),
        target_build: scan.system.full_build(),
        target_user_sid: scan.system.user_sid,
        items,
    })
}

pub fn irreversible_items<'a>(plan: &'a Plan) -> Vec<&'a PlanItem> {
    plan.items
        .iter()
        .filter(|i| i.reversibility != Reversibility::Reversible)
        .collect()
}

pub fn validate_plan(plan: &Plan, catalog: &Catalog, system: &SystemInfo) -> Result<(), String> {
    if plan.schema_version != PLAN_SCHEMA_VERSION {
        return Err(format!(
            "unsupported plan schema_version {}, expected {PLAN_SCHEMA_VERSION}",
            plan.schema_version
        ));
    }
    if plan.catalog_version != catalog.catalog_version {
        return Err(format!(
            "plan catalog_version {} does not match current catalog_version {}",
            plan.catalog_version, catalog.catalog_version
        ));
    }
    if plan.target_build != system.full_build() {
        return Err(format!(
            "stale plan: built for Windows build {}, current is {}",
            plan.target_build,
            system.full_build()
        ));
    }
    if plan.target_user_sid != system.user_sid {
        return Err(format!(
            "user SID mismatch (e.g. UAC switched account): plan targets {}, current is {}",
            plan.target_user_sid, system.user_sid
        ));
    }

    let actions = action_map(catalog);
    let mut seen = HashSet::new();
    for item in &plan.items {
        if !seen.insert(item.action_id.as_str()) {
            return Err(format!("duplicate action ID '{}' in plan", item.action_id));
        }
        let action = actions
            .get(item.action_id.as_str())
            .ok_or_else(|| format!("unknown action ID '{}' in plan", item.action_id))?;
        if !is_known_handler(&action.handler) {
            return Err(format!("unknown handler '{}' in catalog", action.handler));
        }
    }
    Ok(())
}

pub fn apply_plan(
    backend: &dyn StateBackend,
    storage: &dyn RunStorage,
    catalog: &Catalog,
    plan: &Plan,
    confirmations: Confirmations,
) -> Result<RunLog, String> {
    let _lock = storage.acquire_lock()?;
    let system = backend.detect_system()?;
    validate_plan(plan, catalog, &system)?;

    if !confirmations.plan_confirmed {
        return Err("plan execution cancelled: plan was not confirmed".to_string());
    }
    if !irreversible_items(plan).is_empty() && !confirmations.irreversible_confirmed {
        return Err(
            "plan execution cancelled: irreversible operations were not confirmed".to_string(),
        );
    }

    let actions = action_map(catalog);
    let mut log = RunLog {
        schema_version: RUN_LOG_SCHEMA_VERSION,
        plan_id: plan.plan_id.clone(),
        started_at_unix: unix_now(),
        finished_at_unix: None,
        operations: Vec::with_capacity(plan.items.len()),
    };
    storage.save_log(&log)?;

    for item in &plan.items {
        let action = actions[item.action_id.as_str()];
        if let Ok(Some(reason)) = backend.check_policy_conflict(action) {
            log.operations.push(OperationResult {
                action_id: item.action_id.clone(),
                status: OperationStatus::Skipped,
                reason: Some(format!("policy conflict: {reason}")),
                exit_code: None,
                reboot_required: false,
                previous_value: None,
                verified_state: Some("managed by policy".to_string()),
            });
            storage.save_log(&log)?;
            continue;
        }
        let current = match backend.read_state(action) {
            Ok(s) => s,
            Err(e) => {
                log.operations.push(OperationResult {
                    action_id: item.action_id.clone(),
                    status: OperationStatus::Failed,
                    reason: Some(format!("failed to read current state: {e}")),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: None,
                });
                storage.save_log(&log)?;
                continue;
            }
        };

        if action.category == ActionCategory::AppRemoval {
            match backend.inspect_app_removal(action) {
                Ok((true, _, _)) => {}
                Ok((false, state, reason)) => {
                    log.operations.push(OperationResult {
                        action_id: item.action_id.clone(),
                        status: OperationStatus::Skipped,
                        reason: reason.or_else(|| Some("package not removable".to_string())),
                        exit_code: None,
                        reboot_required: false,
                        previous_value: None,
                        verified_state: Some(state),
                    });
                    storage.save_log(&log)?;
                    continue;
                }
                Err(err) => {
                    log.operations.push(OperationResult {
                        action_id: item.action_id.clone(),
                        status: OperationStatus::Failed,
                        reason: Some(err),
                        exit_code: None,
                        reboot_required: false,
                        previous_value: None,
                        verified_state: None,
                    });
                    storage.save_log(&log)?;
                    continue;
                }
            }
        } else if action.category == ActionCategory::Cleanup {
            if let Ok(Some(reason)) = backend.check_cleanup_applicability(action) {
                log.operations.push(OperationResult {
                    action_id: item.action_id.clone(),
                    status: OperationStatus::Skipped,
                    reason: Some(reason),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: Some("unavailable".to_string()),
                });
                storage.save_log(&log)?;
                continue;
            }
        } else if current.describe() != item.observed_state {
            log.operations.push(OperationResult {
                action_id: item.action_id.clone(),
                status: OperationStatus::Skipped,
                reason: Some(format!(
                    "state changed since plan was built: expected '{}', found '{}'",
                    item.observed_state,
                    current.describe()
                )),
                exit_code: None,
                reboot_required: false,
                previous_value: None,
                verified_state: Some(current.describe()),
            });
            storage.save_log(&log)?;
            continue;
        }

        let prev_json = if action.reversibility == Reversibility::Reversible {
            Some(
                serde_json::to_value(&current)
                    .map_err(|e| format!("failed to serialize snapshot: {e}"))?,
            )
        } else {
            None
        };

        let op_idx = log.operations.len();
        log.operations.push(OperationResult {
            action_id: item.action_id.clone(),
            status: OperationStatus::InProgress,
            reason: None,
            exit_code: None,
            reboot_required: false,
            previous_value: prev_json,
            verified_state: None,
        });

        // For reversible settings, persist the snapshot BEFORE mutating OS state.
        if let Err(err) = storage.save_log(&log) {
            log.operations[op_idx].status = OperationStatus::Skipped;
            log.operations[op_idx].reason = Some(format!("snapshot write failed: {err}"));
            continue;
        }

        let free_before = if action.category == ActionCategory::Cleanup {
            backend.volume_free_space(action).ok().flatten()
        } else {
            None
        };
        match backend.apply_action(action) {
            Ok(verified) => {
                log.operations[op_idx].status = OperationStatus::Applied;
                log.operations[op_idx].verified_state = Some(verified.describe());
                if let (Some((vol, before)), Some((_, after))) = (
                    free_before,
                    backend.volume_free_space(action).ok().flatten(),
                ) {
                    let delta = after as i128 - before as i128;
                    log.operations[op_idx].reason = Some(format!(
                        "volume {vol} free delta: {delta:+} bytes (background activity may affect measurement)"
                    ));
                }
            }
            Err(err) => {
                log.operations[op_idx].status = OperationStatus::Failed;
                log.operations[op_idx].reason = Some(err);
            }
        }
        storage.save_log(&log)?;
    }

    log.finished_at_unix = Some(unix_now());
    storage.save_log(&log)?;
    Ok(log)
}

pub fn rollback_log(
    backend: &dyn StateBackend,
    storage: &dyn RunStorage,
    catalog: &Catalog,
    source_log: &RunLog,
    overwrite_conflicts: bool,
) -> Result<RunLog, String> {
    let _lock = storage.acquire_lock()?;
    let _system = backend.detect_system()?;
    let actions = action_map(catalog);

    let mut rollback = RunLog {
        schema_version: RUN_LOG_SCHEMA_VERSION,
        plan_id: format!("{}-rollback", source_log.plan_id),
        started_at_unix: unix_now(),
        finished_at_unix: None,
        operations: Vec::new(),
    };

    for op in source_log.operations.iter().rev() {
        if op.status != OperationStatus::Applied {
            continue;
        }
        let Some(prev_val) = &op.previous_value else {
            rollback.operations.push(OperationResult {
                action_id: op.action_id.clone(),
                status: OperationStatus::Skipped,
                reason: Some("no snapshot recorded".to_string()),
                exit_code: None,
                reboot_required: false,
                previous_value: None,
                verified_state: None,
            });
            continue;
        };
        let Some(action) = actions.get(op.action_id.as_str()) else {
            rollback.operations.push(OperationResult {
                action_id: op.action_id.clone(),
                status: OperationStatus::Failed,
                reason: Some("action missing from current catalog".to_string()),
                exit_code: None,
                reboot_required: false,
                previous_value: None,
                verified_state: None,
            });
            continue;
        };
        let target: RegSnapshot = match serde_json::from_value(prev_val.clone()) {
            Ok(s) => s,
            Err(e) => {
                rollback.operations.push(OperationResult {
                    action_id: op.action_id.clone(),
                    status: OperationStatus::Failed,
                    reason: Some(format!("invalid snapshot: {e}")),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: None,
                });
                continue;
            }
        };

        let current = match backend.read_state(action) {
            Ok(s) => s,
            Err(e) => {
                rollback.operations.push(OperationResult {
                    action_id: op.action_id.clone(),
                    status: OperationStatus::Failed,
                    reason: Some(format!("failed to read current state: {e}")),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: None,
                });
                continue;
            }
        };

        if let Some(expected) = &op.verified_state {
            if current.describe() != *expected && !overwrite_conflicts {
                rollback.operations.push(OperationResult {
                    action_id: op.action_id.clone(),
                    status: OperationStatus::Skipped,
                    reason: Some(format!(
                        "external conflict: expected '{expected}', found '{}'",
                        current.describe()
                    )),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: Some(current.describe()),
                });
                continue;
            }
        }

        match backend.restore_state(action, &target) {
            Ok(verified) if verified == target => {
                rollback.operations.push(OperationResult {
                    action_id: op.action_id.clone(),
                    status: OperationStatus::Applied,
                    reason: Some("restored and verified".to_string()),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: Some(verified.describe()),
                });
            }
            Ok(verified) => {
                rollback.operations.push(OperationResult {
                    action_id: op.action_id.clone(),
                    status: OperationStatus::Failed,
                    reason: Some(format!(
                        "verification mismatch: expected '{}', got '{}'",
                        target.describe(),
                        verified.describe()
                    )),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: Some(verified.describe()),
                });
            }
            Err(err) => {
                rollback.operations.push(OperationResult {
                    action_id: op.action_id.clone(),
                    status: OperationStatus::Failed,
                    reason: Some(err),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: None,
                });
            }
        }
    }

    rollback.finished_at_unix = Some(unix_now());
    storage.save_log(&rollback)?;
    Ok(rollback)
}

/// Shared human-readable scan summary used by both CLI and GUI.
pub fn format_scan_human(result: &ScanResult) -> String {
    let s = &result.system;
    let mut out = format!(
        "OS: {} {} {} ({})\nArch: {}\nUser SID: {}\nElevated: {}\nTarget v1 supported: {}\nCatalog v{} (schema {}): {} actions",
        s.os_name,
        s.edition_id,
        s.display_version,
        s.full_build(),
        s.architecture,
        s.user_sid,
        s.is_elevated,
        s.is_supported_v1_target(),
        result.catalog_version,
        result.schema_version,
        result.actions.len()
    );
    for action in &result.actions {
        let status = if action.applicable {
            "applicable"
        } else {
            "skipped"
        };
        out.push_str(&format!(
            "\n- {} [{}]: {}",
            action.action_id, status, action.current_state
        ));
        if let Some(bytes) = action.estimated_bytes {
            out.push_str(&format!(" (~{:.2} MB)", bytes as f64 / (1024.0 * 1024.0)));
        }
        if let Some(reason) = &action.skip_reason {
            out.push_str(&format!(" ({reason})"));
        }
    }
    out
}

pub fn format_plan_human(plan: &Plan) -> String {
    let mut out = format!(
        "Plan {} (catalog v{}, build {}, SID {}):",
        plan.plan_id, plan.catalog_version, plan.target_build, plan.target_user_sid
    );
    for item in &plan.items {
        out.push_str(&format!(
            "\n- #{}: {} | state={} | admin={} | {:?}",
            item.order, item.action_id, item.observed_state, item.requires_admin, item.reversibility
        ));
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerRequest {
    pub path: String,
    pub args: Vec<String>,
    pub requires_reboot_before: bool,
}

pub trait InstallerBackend {
    fn inspect_file(&self, path: &str) -> Result<(String, Option<String>), String>;
    fn execute(&self, path: &str, args: &[String]) -> Result<i32, String>;
    /// Snapshot of registered product display names from Uninstall registry keys.
    fn installed_products(&self) -> Result<HashSet<String>, String> {
        Ok(HashSet::new())
    }
}

/// Builds an ordered batch installer plan, skipping files with missing path or unknown silent mode.
pub fn build_installer_plan<F>(
    backend: &dyn InstallerBackend,
    system: &SystemInfo,
    requests: &[InstallerRequest],
    resolve_args: F,
) -> Result<(Plan, Vec<(String, String)>), String>
where
    F: Fn(&std::path::Path, &[String]) -> Result<Vec<String>, String>,
{
    if requests.is_empty() {
        return Err("no installer files provided".to_string());
    }
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    for req in requests {
        let path = std::path::Path::new(&req.path);
        let args = match resolve_args(path, &req.args) {
            Ok(a) => a,
            Err(reason) => {
                skipped.push((req.path.clone(), reason));
                continue;
            }
        };
        let (sha256, publisher) = match backend.inspect_file(&req.path) {
            Ok(info) => info,
            Err(reason) => {
                skipped.push((req.path.clone(), reason));
                continue;
            }
        };
        if publisher.as_deref().is_none_or(|value| value.trim().is_empty()) {
            skipped.push((req.path.clone(), "installer signature is missing or invalid".into()));
            continue;
        }
        items.push(PlanItem {
            action_id: format!("install:{}", req.path),
            order: items.len() as u32,
            observed_state: "ready".to_string(),
            requires_admin: true,
            reversibility: Reversibility::Irreversible,
            installer_path: Some(req.path.clone()),
            installer_sha256: Some(sha256),
            publisher,
            args,
            requires_reboot_before: req.requires_reboot_before,
        });
    }
    Ok((
        Plan {
            schema_version: PLAN_SCHEMA_VERSION,
            catalog_version: 1,
            plan_id: generate_plan_id(),
            target_build: system.full_build(),
            target_user_sid: system.user_sid.clone(),
            items,
        },
        skipped,
    ))
}

/// Runs the confirmed installer queue sequentially.
/// Continues independent packages on failure; defers packages needing reboot before start.
/// Returns `(RunLog, reboot_recommended)`.
pub fn apply_installer_plan<F>(
    backend: &dyn InstallerBackend,
    storage: &dyn RunStorage,
    system: &SystemInfo,
    plan: &Plan,
    plan_confirmed: bool,
    interpret_exit: F,
) -> Result<(RunLog, bool), String>
where
    F: Fn(i32) -> (bool, bool),
{
    let _lock = storage.acquire_lock()?;
    if plan.target_build != system.full_build() {
        return Err(format!(
            "stale plan: built for Windows build {}, current is {}",
            plan.target_build,
            system.full_build()
        ));
    }
    if plan.target_user_sid != system.user_sid {
        return Err(format!(
            "user SID mismatch: plan targets {}, current is {}",
            plan.target_user_sid, system.user_sid
        ));
    }
    if !plan_confirmed {
        return Err("installer queue cancelled: plan was not confirmed".to_string());
    }

    let mut log = RunLog {
        schema_version: RUN_LOG_SCHEMA_VERSION,
        plan_id: plan.plan_id.clone(),
        started_at_unix: unix_now(),
        finished_at_unix: None,
        operations: Vec::with_capacity(plan.items.len()),
    };
    storage.save_log(&log)?;

    let mut reboot_pending = false;
    for item in &plan.items {
        let Some(path) = item.installer_path.as_deref() else {
            log.operations.push(OperationResult {
                action_id: item.action_id.clone(),
                status: OperationStatus::Skipped,
                reason: Some("missing installer_path".to_string()),
                exit_code: None,
                reboot_required: false,
                previous_value: None,
                verified_state: None,
            });
            storage.save_log(&log)?;
            continue;
        };

        if item.requires_reboot_before && reboot_pending {
            log.operations.push(OperationResult {
                action_id: item.action_id.clone(),
                status: OperationStatus::DeferredReboot,
                reason: Some("deferred: reboot required before starting this package".to_string()),
                exit_code: None,
                reboot_required: true,
                previous_value: None,
                verified_state: None,
            });
            storage.save_log(&log)?;
            continue;
        }

        let (current_sha, current_publisher) = match backend.inspect_file(path) {
            Ok(info) => info,
            Err(err) => {
                log.operations.push(OperationResult {
                    action_id: item.action_id.clone(),
                    status: OperationStatus::Skipped,
                    reason: Some(format!("pre-launch check failed: {err}")),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: None,
                });
                storage.save_log(&log)?;
                continue;
            }
        };

        let identity_error = match (item.installer_sha256.as_deref(), item.publisher.as_deref()) {
            (Some(expected), Some(publisher)) if !publisher.trim().is_empty() => {
                if !expected.eq_ignore_ascii_case(&current_sha) {
                    Some("file identity mismatch: file changed after planning".to_string())
                } else {
                    super::driver::validate_installer_signature(
                        current_publisher.is_some(), current_publisher.as_deref(), publisher,
                    ).err()
                }
            }
            _ => Some("installer plan has no verified hash or publisher".to_string()),
        };
        if let Some(reason) = identity_error {
            log.operations.push(OperationResult {
                action_id: item.action_id.clone(),
                status: OperationStatus::Skipped,
                reason: Some(reason),
                exit_code: None,
                reboot_required: false,
                previous_value: None,
                verified_state: None,
            });
            storage.save_log(&log)?;
            continue;
        }

        let before_products = backend.installed_products().ok();
        match backend.execute(path, &item.args) {
            Ok(code) => {
                let (ok, needs_reboot) = interpret_exit(code);
                if needs_reboot {
                    reboot_pending = true;
                }
                let verified_state = if ok {
                    before_products.as_ref().and_then(|before| {
                        backend.installed_products().ok().map(|after| {
                            let mut added: Vec<String> =
                                after.difference(before).cloned().collect();
                            added.sort();
                            if added.is_empty() {
                                "no new Uninstall entry detected".to_string()
                            } else {
                                format!("registered: {}", added.join(", "))
                            }
                        })
                    })
                } else {
                    None
                };
                log.operations.push(OperationResult {
                    action_id: item.action_id.clone(),
                    status: if ok {
                        OperationStatus::Applied
                    } else {
                        OperationStatus::Failed
                    },
                    reason: if needs_reboot {
                        Some("reboot required after installation".to_string())
                    } else if !ok {
                        Some(format!("installer exited with code {code}"))
                    } else {
                        None
                    },
                    exit_code: Some(code),
                    reboot_required: needs_reboot,
                    previous_value: None,
                    verified_state,
                });
            }
            Err(err) => {
                log.operations.push(OperationResult {
                    action_id: item.action_id.clone(),
                    status: OperationStatus::Failed,
                    reason: Some(err),
                    exit_code: None,
                    reboot_required: false,
                    previous_value: None,
                    verified_state: None,
                });
            }
        }
        storage.save_log(&log)?;
    }

    log.finished_at_unix = Some(unix_now());
    storage.save_log(&log)?;
    Ok((log, reboot_pending))
}

pub fn format_installer_plan_human(plan: &Plan, skipped: &[(String, String)]) -> String {
    let mut out = format!(
        "Installer Queue {} (build {}, SID {}):",
        plan.plan_id, plan.target_build, plan.target_user_sid
    );
    for item in &plan.items {
        let publisher = item.publisher.as_deref().unwrap_or("unsigned/unknown");
        let sha = item
            .installer_sha256
            .as_deref()
            .map(|h| &h[..h.len().min(12)])
            .unwrap_or("none");
        out.push_str(&format!(
            "\n- #{}: {} | publisher={} | sha256={}... | admin={} | args={:?} | defer_on_reboot={}",
            item.order,
            item.installer_path.as_deref().unwrap_or("?"),
            publisher,
            sha,
            item.requires_admin,
            item.args,
            item.requires_reboot_before
        ));
    }
    for (path, reason) in skipped {
        out.push_str(&format!("\n- SKIPPED {}: {reason}", path));
    }
    out
}

pub fn format_log_human(log: &RunLog) -> String {
    let state = if log.finished_at_unix.is_some() {
        "finished"
    } else {
        "INTERRUPTED"
    };
    let mut out = format!("RunLog {} [{}]:", log.plan_id, state);
    for op in &log.operations {
        out.push_str(&format!("\n- {} [{:?}]", op.action_id, op.status));
        if let Some(v) = &op.verified_state {
            out.push_str(&format!(" verified={v}"));
        }
        if let Some(r) = &op.reason {
            out.push_str(&format!(" ({r})"));
        }
    }
    out
}

/// Shared human-readable hardware and driver readiness report for CLI and GUI.
pub fn format_hardware_human(report: &crate::core::model::HardwareReport) -> String {
    let b = &report.board;
    let total_ram_gb: f64 = report
        .ram
        .iter()
        .map(|r| r.capacity_bytes as f64)
        .sum::<f64>()
        / (1024.0 * 1024.0 * 1024.0);
    let mut out = format!(
        "Hardware & Driver Readiness (schema {}):\nBoard: {} {} ({})\nBIOS: {} {} ({})\nRAM: {:.1} GB ({} stick(s))",
        report.schema_version,
        b.manufacturer,
        b.product,
        b.version,
        b.bios_vendor,
        b.bios_version,
        b.bios_date,
        total_ram_gb,
        report.ram.len()
    );
    for cpu in &report.cpus {
        out.push_str(&format!(
            "\nCPU: {} ({}C/{}T, {} MHz)",
            cpu.name, cpu.cores, cpu.threads, cpu.max_clock_mhz
        ));
    }
    for disk in &report.disks {
        let gb = disk.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        out.push_str(&format!(
            "\nDisk: {} [{}/{}] {:.1} GB fw={}",
            disk.model, disk.bus_type, disk.media_type, gb, disk.firmware
        ));
    }
    out.push_str(&format!(
        "\nProblem / missing-driver devices: {}",
        report.problem_devices.len()
    ));
    for dev in &report.problem_devices {
        out.push_str(&format!(
            "\n- [{}] {} (code={}) hwid={}",
            dev.class,
            dev.name,
            dev.problem_code,
            dev.hardware_ids.first().map(String::as_str).unwrap_or("-")
        ));
    }
    let ms_count = report
        .key_drivers
        .iter()
        .filter(|d| d.is_generic_microsoft)
        .count();
    out.push_str(&format!(
        "\nKey signed drivers: {} (generic Microsoft: {})",
        report.key_drivers.len(),
        ms_count
    ));
    for drv in &report.key_drivers {
        let tag = if drv.is_generic_microsoft { " [MS]" } else { "" };
        out.push_str(&format!(
            "\n- [{}] {}{} | {} | v{} ({}) | {}",
            drv.device_class,
            drv.device_name,
            tag,
            drv.provider,
            drv.version,
            drv.date,
            drv.hardware_id
        ));
    }
    out
}
