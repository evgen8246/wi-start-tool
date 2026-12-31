use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use wi_start_tool::cli::{
    parse_args, run_with_deps, Command, InstallArg, EXIT_NON_INTERACTIVE, EXIT_OK, EXIT_USAGE,
};
use wi_start_tool::core::{
    apply_installer_plan, apply_plan, build_installer_plan, build_plan, format_hardware_human,
    format_scan_human, rollback_log, run_scan, Action, ActionCategory, ActionScope, Catalog,
    device_is_firmware, device_is_problematic, Confirmations, DriverLog, DriverOperation,
    DriverOperationStatus, DriverPlan, DriverPlanItem, DriverQueueStorage, DriverSource,
    DriverUpdate, HardwareDevice, InstallerBackend, InstallerRequest, OperationStatus, Plan,
    RegSnapshot, UpdateIdentity, DRIVER_LOG_SCHEMA_VERSION, DRIVER_PLAN_SCHEMA_VERSION,
    Reversibility, RunLog, RunStorage, StateBackend, SystemInfo, SystemProbe,
    CATALOG_SCHEMA_VERSION,
};
use wi_start_tool::platform::windows::hardware::{is_generic_microsoft_driver, parse_hardware_json};
use wi_start_tool::platform::windows::appx::{
    dependency_note, evaluate_batch, evaluate_matches, parse_appx_json, ps_single_quote,
    AppxInspectResult, AppxPackageInfo,
};
use wi_start_tool::platform::windows::cleanup::{
    clean_dir, estimate_dir, is_within_root, parse_dism_cleanup_recommended,
};
use wi_start_tool::platform::windows::installer::{
    detect_exe_framework_from_bytes, interpret_exit_code, resolve_silent_args, ExeFramework,
};
use wi_start_tool::platform::windows::{os_name_from_build, policy_value_conflicts};
use wi_start_tool::storage::{
    load_embedded_catalog, parse_catalog, parse_driver_log, parse_driver_plan, FileStorage,
};

#[derive(Clone)]
struct MockBackend {
    system: Rc<RefCell<SystemInfo>>,
    values: Rc<RefCell<HashMap<String, RegSnapshot>>>,
    conflicts: Rc<RefCell<HashMap<String, String>>>,
    cleanup_checks: Rc<RefCell<Vec<String>>>,
    apply_target: RegSnapshot,
}

impl MockBackend {
    fn new(system: SystemInfo, initial: RegSnapshot) -> Self {
        let mut map = HashMap::new();
        map.insert("privacy-advertising-id".to_string(), initial);
        Self {
            system: Rc::new(RefCell::new(system)),
            values: Rc::new(RefCell::new(map)),
            conflicts: Rc::new(RefCell::new(HashMap::new())),
            cleanup_checks: Rc::new(RefCell::new(Vec::new())),
            apply_target: RegSnapshot::Dword { value: 0 },
        }
    }

    fn set_conflict(&self, id: &str, reason: &str) {
        self.conflicts
            .borrow_mut()
            .insert(id.to_string(), reason.to_string());
    }

    fn get(&self, id: &str) -> RegSnapshot {
        self.values
            .borrow()
            .get(id)
            .cloned()
            .unwrap_or(RegSnapshot::Absent)
    }

    fn set(&self, id: &str, val: RegSnapshot) {
        self.values.borrow_mut().insert(id.to_string(), val);
    }
}

impl SystemProbe for MockBackend {
    fn detect_system(&self) -> Result<SystemInfo, String> {
        Ok(self.system.borrow().clone())
    }
}

impl StateBackend for MockBackend {
    fn check_cleanup_applicability(&self, action: &Action) -> Result<Option<String>, String> {
        self.cleanup_checks.borrow_mut().push(action.id.clone());
        Ok(None)
    }

    fn read_state(&self, action: &Action) -> Result<RegSnapshot, String> {
        Ok(self.get(&action.id))
    }

    fn apply_action(&self, action: &Action) -> Result<RegSnapshot, String> {
        self.set(&action.id, self.apply_target.clone());
        Ok(self.get(&action.id))
    }

    fn restore_state(&self, action: &Action, target: &RegSnapshot) -> Result<RegSnapshot, String> {
        self.set(&action.id, target.clone());
        Ok(self.get(&action.id))
    }

    fn check_policy_conflict(&self, action: &Action) -> Result<Option<String>, String> {
        Ok(self.conflicts.borrow().get(&action.id).cloned())
    }
}

#[test]
fn planning_checks_only_selected_actions() {
    let catalog = sample_catalog();
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Absent);
    build_plan(&backend, &catalog, &["privacy-advertising-id".into()]).unwrap();
    assert!(backend.cleanup_checks.borrow().is_empty());
    build_plan(&backend, &catalog, &["cleanup-user-temp".into()]).unwrap();
    assert_eq!(*backend.cleanup_checks.borrow(), ["cleanup-user-temp"]);
}

struct MemoryStorage {
    locked: Rc<RefCell<bool>>,
    fail_on_save_call: Option<usize>,
    save_calls: Rc<RefCell<usize>>,
    logs: Rc<RefCell<Vec<RunLog>>>,
}

impl MemoryStorage {
    fn new(fail_on_save_call: Option<usize>) -> Self {
        Self {
            locked: Rc::new(RefCell::new(false)),
            fail_on_save_call,
            save_calls: Rc::new(RefCell::new(0)),
            logs: Rc::new(RefCell::new(Vec::new())),
        }
    }
}

struct MemLock(Rc<RefCell<bool>>);
impl Drop for MemLock {
    fn drop(&mut self) {
        *self.0.borrow_mut() = false;
    }
}

impl RunStorage for MemoryStorage {
    fn acquire_lock(&self) -> Result<Box<dyn std::any::Any>, String> {
        if *self.locked.borrow() {
            return Err("another run is active".to_string());
        }
        *self.locked.borrow_mut() = true;
        Ok(Box::new(MemLock(self.locked.clone())))
    }

    fn save_plan(&self, _plan: &Plan) -> Result<(), String> {
        Ok(())
    }

    fn save_log(&self, log: &RunLog) -> Result<(), String> {
        let mut calls = self.save_calls.borrow_mut();
        *calls += 1;
        if self.fail_on_save_call == Some(*calls) {
            return Err("simulated disk write failure".to_string());
        }
        self.logs.borrow_mut().push(log.clone());
        Ok(())
    }

    fn find_interrupted_logs(&self) -> Result<Vec<RunLog>, String> {
        Ok(self
            .logs
            .borrow()
            .iter()
            .filter(|l| l.finished_at_unix.is_none())
            .cloned()
            .collect())
    }
}

fn sample_win11_pro() -> SystemInfo {
    SystemInfo {
        os_name: os_name_from_build(26300).to_string(),
        edition_id: "Professional".to_string(),
        display_version: "26H2".to_string(),
        architecture: "x64".to_string(),
        build: 26300,
        ubr: 10251,
        user_sid: "S-1-5-21-1000-2000-3000-1001".to_string(),
        is_elevated: false,
    }
}

fn sample_catalog() -> Catalog {
    load_embedded_catalog().expect("embedded catalog should be valid")
}

#[test]
fn os_name_uses_build_number_not_product_name() {
    assert_eq!(os_name_from_build(19045), "Windows 10");
    assert_eq!(os_name_from_build(22000), "Windows 11");
    assert_eq!(os_name_from_build(26300), "Windows 11");
}

#[test]
fn catalog_validation_rejects_bad_schema_duplicate_and_unknown_handler() {
    assert!(parse_catalog(r#"{"schema_version":99,"catalog_version":1,"actions":[]}"#).is_err());

    let dup = Catalog {
        schema_version: CATALOG_SCHEMA_VERSION,
        catalog_version: 1,
        actions: vec![
            Action {
                id: "privacy-advertising-id".into(),
                version: 1,
                title: "A".into(),
                category: ActionCategory::Privacy,
                scope: ActionScope::CurrentUser,
                requires_admin: false,
                impact: "i".into(),
                reversibility: Reversibility::Reversible,
                handler: "hkcu_advertising_id".into(),
                package_id: None,
                reinstall_hint: None,
            },
            Action {
                id: "privacy-advertising-id".into(),
                version: 1,
                title: "B".into(),
                category: ActionCategory::Privacy,
                scope: ActionScope::CurrentUser,
                requires_admin: false,
                impact: "i".into(),
                reversibility: Reversibility::Reversible,
                handler: "hkcu_advertising_id".into(),
                package_id: None,
                reinstall_hint: None,
            },
        ],
    };
    assert!(parse_catalog(&serde_json::to_string(&dup).unwrap()).is_err());

    let bad_handler = Catalog {
        schema_version: CATALOG_SCHEMA_VERSION,
        catalog_version: 1,
        actions: vec![Action {
            id: "x".into(),
            version: 1,
            title: "X".into(),
            category: ActionCategory::Privacy,
            scope: ActionScope::CurrentUser,
            requires_admin: false,
            impact: "i".into(),
            reversibility: Reversibility::Reversible,
            handler: "does_not_exist".into(),
            package_id: None,
            reinstall_hint: None,
        }],
    };
    assert!(parse_catalog(&serde_json::to_string(&bad_handler).unwrap()).is_err());
}

#[test]
fn full_cycle_scan_plan_apply_rollback_and_absent_restore() {
    let catalog = sample_catalog();
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Absent);
    let storage = MemoryStorage::new(None);

    let scan = run_scan(&backend, &catalog).unwrap();
    assert!(scan.actions[0].applicable);
    assert!(format_scan_human(&scan).contains("privacy-advertising-id [applicable]"));

    let plan = build_plan(&backend, &catalog, &["privacy-advertising-id".into()]).unwrap();
    let log = apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap();
    assert_eq!(log.operations[0].status, OperationStatus::Applied);
    assert_eq!(backend.get("privacy-advertising-id"), RegSnapshot::Dword { value: 0 });

    let rb = rollback_log(&backend, &storage, &catalog, &log, false).unwrap();
    assert_eq!(rb.operations[0].status, OperationStatus::Applied);
    assert_eq!(backend.get("privacy-advertising-id"), RegSnapshot::Absent);
}

#[test]
fn confirmation_refusal_and_irreversible_gate_block_execution() {
    let mut catalog = sample_catalog();
    catalog
        .actions
        .iter_mut()
        .find(|a| a.id == "privacy-advertising-id")
        .unwrap()
        .reversibility = Reversibility::Irreversible;
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Dword { value: 1 });
    let storage = MemoryStorage::new(None);
    let plan = build_plan(&backend, &catalog, &["privacy-advertising-id".into()]).unwrap();

    assert!(apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: false,
            irreversible_confirmed: true,
        },
    )
    .is_err());
    assert!(apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: false,
        },
    )
    .is_err());
    assert_eq!(backend.get("privacy-advertising-id"), RegSnapshot::Dword { value: 1 });
}


#[test]
fn stale_plan_build_sid_and_state_change_are_blocked_or_skipped() {
    let catalog = sample_catalog();
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Dword { value: 1 });
    let storage = MemoryStorage::new(None);
    let plan = build_plan(&backend, &catalog, &["privacy-advertising-id".into()]).unwrap();

    // UAC / different user SID mismatch
    let mut other_sid = sample_win11_pro();
    other_sid.user_sid = "S-1-5-21-9999-9999-9999-500".into();
    *backend.system.borrow_mut() = other_sid;
    assert!(apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap_err()
    .contains("SID mismatch"));

    // Build mismatch
    let mut other_build = sample_win11_pro();
    other_build.ubr = 99999;
    *backend.system.borrow_mut() = other_build;
    assert!(apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap_err()
    .contains("stale plan"));

    // External state change between plan and apply -> skipped
    *backend.system.borrow_mut() = sample_win11_pro();
    backend.set("privacy-advertising-id", RegSnapshot::Dword { value: 0 });
    let log = apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap();
    assert_eq!(log.operations[0].status, OperationStatus::Skipped);
}

#[test]
fn snapshot_write_failure_skips_setting_without_mutating_state() {
    let catalog = sample_catalog();
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Dword { value: 1 });
    // Call #1 is initial log; call #2 is the pre-apply snapshot save.
    let storage = MemoryStorage::new(Some(2));
    let plan = build_plan(&backend, &catalog, &["privacy-advertising-id".into()]).unwrap();

    let log = apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap();
    assert_eq!(log.operations[0].status, OperationStatus::Skipped);
    assert!(log.operations[0]
        .reason
        .as_deref()
        .unwrap()
        .contains("snapshot write failed"));
    assert_eq!(backend.get("privacy-advertising-id"), RegSnapshot::Dword { value: 1 });
}


#[test]
fn rollback_detects_external_conflict_and_keeps_current_value() {
    let catalog = sample_catalog();
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Dword { value: 1 });
    let storage = MemoryStorage::new(None);
    let plan = build_plan(&backend, &catalog, &["privacy-advertising-id".into()]).unwrap();
    let log = apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap();

    backend.set("privacy-advertising-id", RegSnapshot::Dword { value: 1 });
    let rb = rollback_log(&backend, &storage, &catalog, &log, false).unwrap();
    assert_eq!(rb.operations[0].status, OperationStatus::Skipped);
    assert!(rb.operations[0]
        .reason
        .as_deref()
        .unwrap()
        .contains("external conflict"));
    assert_eq!(backend.get("privacy-advertising-id"), RegSnapshot::Dword { value: 1 });
}


#[test]
fn file_storage_lock_and_interrupted_log_detection() {
    let dir = std::env::temp_dir().join(format!("wi-start-tool-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let storage = FileStorage::new(dir.clone());

    let lock = storage.acquire_lock().expect("first lock should succeed");
    assert!(storage.active_lock_description().unwrap().is_some());
    assert!(storage.acquire_lock().is_err(), "concurrent lock must fail");
    drop(lock);
    assert!(storage.active_lock_description().unwrap().is_none());
    assert!(storage.acquire_lock().is_ok(), "lock should release on drop");

    let interrupted = RunLog {
        schema_version: 1,
        plan_id: "plan-interrupted".into(),
        started_at_unix: 100,
        finished_at_unix: None,
        operations: vec![],
    };
    storage.save_log(&interrupted).unwrap();
    assert_eq!(storage.find_interrupted_logs().unwrap().len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn driver_plan_and_log_storage_are_versioned_and_separate_from_legacy_logs() {
    let root = std::env::temp_dir().join(format!("wi-start-tool-driver-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let storage = FileStorage::new(root.clone());
    let target = HardwareDevice {
        instance_id: "PCI\\TEST\\0".into(),
        name: "Display Adapter".into(),
        class: "Display".into(),
        manufacturer: "Vendor".into(),
        hardware_ids: vec!["PCI\\VEN_1002".into()],
        compatible_ids: Vec::new(),
        status: Some("OK".into()),
        problem_code: Some(0),
        installed_driver: None,
    };
    let candidate = DriverUpdate {
        identity: UpdateIdentity {
            update_id: "11111111-2222-3333-4444-555555555555".into(),
            revision: 1,
        },
        title: "Display driver".into(),
        devices: Vec::new(),
        components: Vec::new(),
        firmware_class: false,
        downloaded: false,
        eula_accepted: false,
        eula_text: None,
        max_download_bytes: Some(1024),
        reboot_behavior: Some("1".into()),
    };
    let plan = DriverPlan {
        schema_version: DRIVER_PLAN_SCHEMA_VERSION,
        plan_id: "driver-test-plan".into(),
        target_build: "26300.10251".into(),
        target_user_sid: "S-1-5-21-1".into(),
        items: vec![DriverPlanItem {
            order: 0,
            source: DriverSource::WindowsUpdate,
            candidate,
            targets: vec![target.clone()],
            manual_package: None,
        }],
    };
    let log = DriverLog {
        schema_version: DRIVER_LOG_SCHEMA_VERSION,
        plan_id: plan.plan_id.clone(),
        started_at_unix: 1,
        finished_at_unix: None,
        restore_point_sequence: None,
        operations: vec![DriverOperation {
            target_driver_version: None,
            update_id: plan.items[0].candidate.identity.update_id.clone(),
            revision: 1,
            source: DriverSource::WindowsUpdate,
            target_instance_ids: vec![target.instance_id.clone()],
            status: DriverOperationStatus::Pending,
            file_sha256: Vec::new(),
            hresult: None,
            reboot_required: false,
            reason: None,
            before: vec![target],
            after: Vec::new(),
        }],
    };

    storage.save_driver_plan(&plan).unwrap();
    storage.ensure_new_driver_run(&log.plan_id).unwrap();
    storage.save_driver_log(&log).unwrap();
    assert!(storage.ensure_new_driver_run(&log.plan_id).is_err());
    let legacy_dir = root.join("driver-logs");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    let legacy = legacy_dir.join(format!("{}.json", log.plan_id));
    std::fs::rename(storage.driver_log_path(&log.plan_id), &legacy).unwrap();
    assert!(storage.ensure_new_driver_run(&log.plan_id).is_err());
    assert_eq!(storage.find_interrupted_driver_logs().unwrap(), vec![log.clone()]);
    std::fs::rename(legacy, storage.driver_log_path(&log.plan_id)).unwrap();
    assert_eq!(
        storage
            .load_driver_plan_file(&storage.driver_plan_path(&plan.plan_id))
            .unwrap(),
        plan
    );
    assert_eq!(
        storage
            .load_driver_log_file(&storage.driver_log_path(&log.plan_id))
            .unwrap(),
        log
    );
    assert_eq!(storage.find_interrupted_driver_logs().unwrap().len(), 1);
    assert!(storage.find_interrupted_logs().unwrap().is_empty());
    assert!(storage.latest_applied_log().unwrap().is_none());
    assert!(parse_driver_plan(
        &serde_json::to_string(&DriverPlan {
            schema_version: DRIVER_PLAN_SCHEMA_VERSION + 1,
            ..storage
                .load_driver_plan_file(&storage.driver_plan_path("driver-test-plan"))
                .unwrap()
        })
        .unwrap()
    )
    .is_err());
    assert!(parse_driver_log(&serde_json::to_string(&log).unwrap()).is_ok());

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cli_parsing_and_non_interactive_guards() {
    assert_eq!(
        parse_args(["scan", "--json"].map(String::from)).unwrap(),
        Command::Scan { json: true }
    );
    assert_eq!(
        parse_args(["plan", "--select", "privacy-advertising-id"].map(String::from)).unwrap(),
        Command::Plan {
            select: vec!["privacy-advertising-id".into()],
            out: None,
            json: false
        }
    );
    assert!(parse_args(["bogus"].map(String::from)).is_err());

    let dir = std::env::temp_dir().join(format!("wi-start-tool-cli-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let storage = FileStorage::new(dir.clone());
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Dword { value: 1 });

    assert_eq!(
        run_with_deps(["scan", "--json"].map(String::from), &backend, &storage, false),
        EXIT_OK
    );
    assert_eq!(
        run_with_deps(
            ["plan", "--select", "privacy-advertising-id"].map(String::from),
            &backend,
            &storage,
            false
        ),
        EXIT_OK
    );
    assert_eq!(
        run_with_deps(["bogus"].map(String::from), &backend, &storage, false),
        EXIT_USAGE
    );
    assert_eq!(
        run_with_deps(["apply", "--plan", "p.json"].map(String::from), &backend, &storage, false),
        EXIT_NON_INTERACTIVE
    );
    assert_eq!(
        run_with_deps(["rollback", "--log", "l.json"].map(String::from), &backend, &storage, false),
        EXIT_NON_INTERACTIVE
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn privacy_catalog_has_all_14_settings_and_handles_policy_conflicts() {
    let catalog = sample_catalog();
    assert_eq!(catalog.actions.len(), 34);
    let privacy_count = catalog
        .actions
        .iter()
        .filter(|a| a.category == ActionCategory::Privacy)
        .count();
    let cleanup_count = catalog
        .actions
        .iter()
        .filter(|a| a.category == ActionCategory::Cleanup)
        .count();
    let appx_count = catalog
        .actions
        .iter()
        .filter(|a| a.category == ActionCategory::AppRemoval)
        .count();
    assert_eq!(privacy_count, 14);
    assert_eq!(cleanup_count, 7);
    assert_eq!(appx_count, 13);
    assert!(catalog
        .actions
        .iter()
        .filter(|a| a.category == ActionCategory::Privacy)
        .all(|a| a.reversibility == Reversibility::Reversible));
    assert!(catalog
        .actions
        .iter()
        .filter(|a| a.category == ActionCategory::Cleanup)
        .all(|a| a.reversibility == Reversibility::Irreversible));

    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Dword { value: 1 });
    let storage = MemoryStorage::new(None);
    let plan = build_plan(&backend, &catalog, &["privacy-advertising-id".into()]).unwrap();

    // Policy appears after plan was built -> apply must skip with policy conflict.
    backend.set_conflict(
        "privacy-advertising-id",
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo [DisabledByGroupPolicy]=1",
    );
    let scan = run_scan(&backend, &catalog).unwrap();
    let adv = scan
        .actions
        .iter()
        .find(|s| s.action_id == "privacy-advertising-id")
        .unwrap();
    assert!(!adv.applicable);
    assert!(adv.skip_reason.as_deref().unwrap().contains("policy conflict"));

    let log = apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap();
    assert_eq!(log.operations[0].status, OperationStatus::Skipped);
    assert!(log.operations[0].reason.as_deref().unwrap().contains("policy conflict"));
    assert_eq!(backend.get("privacy-advertising-id"), RegSnapshot::Dword { value: 1 });
}

#[test]
fn cleanup_traversal_prefix_boundary_and_dism_parser() {
    let base = std::env::temp_dir().join(format!("wi-start-tool-clean-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("root");
    let sub = root.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let outside = base.join("outside.txt");
    std::fs::write(&outside, b"keep").unwrap();
    std::fs::write(root.join("thumbcache_32.db"), b"12345").unwrap();
    std::fs::write(sub.join("other.bin"), b"123").unwrap();

    let canon_root = std::fs::canonicalize(&root).unwrap();
    assert!(is_within_root(&canon_root, &root.join("thumbcache_32.db")));
    assert!(!is_within_root(&canon_root, &root.join("..").join("outside.txt")));

    assert_eq!(estimate_dir(&root, Some("thumbcache_")), 5);
    assert_eq!(estimate_dir(&root, None), 8);

    let outcome = clean_dir(&root, Some("thumbcache_")).unwrap();
    assert_eq!(outcome.deleted_files, 1);
    assert_eq!(outcome.deleted_bytes, 5);
    assert!(root.exists(), "root directory must never be deleted");
    assert!(sub.join("other.bin").exists(), "non-matching file must remain");
    assert!(outside.exists(), "outside file must remain");

    assert_eq!(
        parse_dism_cleanup_recommended("Component Store Cleanup Recommended : Yes").unwrap(),
        true
    );
    assert_eq!(
        parse_dism_cleanup_recommended("Component Store Cleanup Recommended : No").unwrap(),
        false
    );
    assert_eq!(
        parse_dism_cleanup_recommended("Рекомендуется очистка хранилища компонентов: Да").unwrap(),
        true
    );
    assert!(parse_dism_cleanup_recommended("unexpected output").is_err());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn cleanup_requires_separate_irreversible_confirmation() {
    let catalog = sample_catalog();
    let backend = MockBackend::new(sample_win11_pro(), RegSnapshot::Absent);
    let storage = MemoryStorage::new(None);
    let plan = build_plan(&backend, &catalog, &["cleanup-user-temp".into()]).unwrap();
    assert!(apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: false,
        },
    )
    .is_err());
    let log = apply_plan(
        &backend,
        &storage,
        &catalog,
        &plan,
        Confirmations {
            plan_confirmed: true,
            irreversible_confirmed: true,
        },
    )
    .unwrap();
    assert_eq!(log.operations[0].status, OperationStatus::Applied);
}

#[test]
fn appx_matching_escaping_and_xbox_preservation() {
    assert_eq!(ps_single_quote("a'b"), "'a''b'");
    assert!(parse_appx_json("").unwrap().is_empty());

    let one = parse_appx_json(
        r#"{"Name":"Microsoft.GamingApp","PackageFullName":"Microsoft.GamingApp_1.0_x64__8wekyb3d8bbwe","PackageFamilyName":"Microsoft.GamingApp_8wekyb3d8bbwe","NonRemovable":false}"#,
    )
    .unwrap();
    assert_eq!(one.len(), 1);
    let dep = dependency_note("Microsoft.GamingApp").unwrap();
    assert!(dep.contains("Microsoft.XboxGamingOverlay"));
    assert!(dep.contains("Microsoft.XboxIdentityProvider"));

    assert_eq!(evaluate_matches(&[], None, None), AppxInspectResult::NotInstalled);
    assert_eq!(
        evaluate_matches(&[one[0].clone(), one[0].clone()], None, None),
        AppxInspectResult::Ambiguous(2)
    );
    let non_rem = AppxPackageInfo {
        non_removable: true,
        ..one[0].clone()
    };
    assert!(matches!(
        evaluate_matches(&[non_rem], None, None),
        AppxInspectResult::NonRemovable(_)
    ));
    assert!(matches!(
        evaluate_matches(&one, None, Some(dep)),
        AppxInspectResult::Removable { .. }
    ));

    let catalog = sample_catalog();
    let xbox = catalog.actions.iter().find(|a| a.id == "appx-xbox").unwrap();
    assert_eq!(xbox.package_id.as_deref(), Some("Microsoft.GamingApp"));
    assert_eq!(xbox.reversibility, Reversibility::ReinstallOnly);
    assert!(xbox.reinstall_hint.is_some());
    assert!(catalog
        .actions
        .iter()
        .filter(|a| a.category == ActionCategory::AppRemoval)
        .all(|a| a.scope == ActionScope::CurrentUser && a.reversibility == Reversibility::ReinstallOnly));
}

struct MockInstallerBackend {
    hashes: Rc<RefCell<HashMap<String, String>>>,
    codes: Rc<RefCell<HashMap<String, i32>>>,
    products: Rc<RefCell<std::collections::HashSet<String>>>,
}

impl InstallerBackend for MockInstallerBackend {
    fn inspect_file(&self, path: &str) -> Result<(String, Option<String>), String> {
        self.hashes
            .borrow()
            .get(path)
            .cloned()
            .map(|h| (h, Some("CN=Test Publisher".into())))
            .ok_or_else(|| format!("missing file: {path}"))
    }

    fn execute(&self, path: &str, _args: &[String]) -> Result<i32, String> {
        if path == "c.msi" {
            self.products.borrow_mut().insert("Mock App C".into());
        }
        Ok(*self.codes.borrow().get(path).unwrap_or(&0))
    }

    fn installed_products(&self) -> Result<std::collections::HashSet<String>, String> {
        Ok(self.products.borrow().clone())
    }
}

#[test]
fn installer_queue_requires_a_valid_unchanged_signature() {
    struct SignatureBackend {
        publisher: RefCell<Option<String>>,
        executions: std::cell::Cell<usize>,
    }
    impl InstallerBackend for SignatureBackend {
        fn inspect_file(&self, _: &str) -> Result<(String, Option<String>), String> {
            Ok(("ab".repeat(32), self.publisher.borrow().clone()))
        }
        fn execute(&self, _: &str, _: &[String]) -> Result<i32, String> {
            self.executions.set(self.executions.get() + 1);
            Ok(0)
        }
    }
    let backend = SignatureBackend {
        publisher: RefCell::new(None),
        executions: std::cell::Cell::new(0),
    };
    let system = sample_win11_pro();
    let requests = [InstallerRequest {
        path: "setup.exe".into(),
        args: vec![],
        requires_reboot_before: false,
    }];
    let resolve = |_: &std::path::Path, _: &[String]| Ok(vec![]);
    let (unsigned, skipped) = build_installer_plan(&backend, &system, &requests, resolve).unwrap();
    assert!(unsigned.items.is_empty());
    assert!(skipped[0].1.contains("signature"));

    *backend.publisher.borrow_mut() = Some("Trusted publisher".into());
    let (plan, _) = build_installer_plan(&backend, &system, &requests, resolve).unwrap();
    let storage = MemoryStorage::new(None);
    for publisher in [None, Some("Different publisher".into())] {
        *backend.publisher.borrow_mut() = publisher;
        let (log, _) = apply_installer_plan(
            &backend, &storage, &system, &plan, true, interpret_exit_code,
        ).unwrap();
        assert_eq!(log.operations[0].status, OperationStatus::Skipped);
    }
    *backend.publisher.borrow_mut() = Some("Trusted publisher".into());
    let mut incomplete = plan.clone();
    incomplete.items[0].publisher = None;
    let (log, _) = apply_installer_plan(
        &backend, &storage, &system, &incomplete, true, interpret_exit_code,
    ).unwrap();
    assert_eq!(log.operations[0].status, OperationStatus::Skipped);
    assert_eq!(backend.executions.get(), 0);
}

#[test]
fn installer_queue_silent_mode_hash_mismatch_failure_and_deferred_reboot() {
    let sys = sample_win11_pro();
    let hashes = Rc::new(RefCell::new(HashMap::from([
        ("a.msi".into(), "11".repeat(32)),
        ("b.exe".into(), "22".repeat(32)),
        ("c.msi".into(), "33".repeat(32)),
        ("d.msi".into(), "44".repeat(32)),
        ("e.msi".into(), "55".repeat(32)),
    ])));
    let codes = Rc::new(RefCell::new(HashMap::from([
        ("a.msi".into(), 1603), // fails; queue must continue
        ("c.msi".into(), 3010), // succeeds, sets reboot_pending
        ("d.msi".into(), 0),    // independent; runs even while reboot pending
        ("e.msi".into(), 0),    // requires_reboot_before; must be deferred
    ])));
    let backend = MockInstallerBackend {
        hashes: hashes.clone(),
        codes,
        products: Rc::new(RefCell::new(std::collections::HashSet::new())),
    };
    let storage = MemoryStorage::new(None);

    let requests = vec![
        InstallerRequest {
            path: "a.msi".into(),
            args: vec![],
            requires_reboot_before: false,
        },
        InstallerRequest {
            path: "unknown.exe".into(),
            args: vec![],
            requires_reboot_before: false,
        },
        InstallerRequest {
            path: "b.exe".into(),
            args: vec!["/VERYSILENT".into()],
            requires_reboot_before: false,
        },
        InstallerRequest {
            path: "c.msi".into(),
            args: vec![],
            requires_reboot_before: false,
        },
        InstallerRequest {
            path: "d.msi".into(),
            args: vec![],
            requires_reboot_before: false,
        },
        InstallerRequest {
            path: "e.msi".into(),
            args: vec![],
            requires_reboot_before: true,
        },
    ];

    let (plan, skipped) = build_installer_plan(&backend, &sys, &requests, |p, args| {
        resolve_silent_args(p, args).map(|(_, a)| a)
    })
    .unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, "unknown.exe");
    assert!(skipped[0].1.contains("unknown silent mode"));
    assert_eq!(plan.items.len(), 5);
    assert!(plan.items[0].args.contains(&"/norestart".to_string()));

    // Simulate file tampering after planning for b.exe.
    hashes.borrow_mut().insert("b.exe".into(), "ff".repeat(32));

    let (log, reboot_needed) =
        apply_installer_plan(&backend, &storage, &sys, &plan, true, interpret_exit_code).unwrap();
    assert!(reboot_needed);
    assert_eq!(log.operations[0].status, OperationStatus::Failed); // a.msi (1603)
    assert_eq!(log.operations[0].exit_code, Some(1603));
    assert_eq!(log.operations[1].status, OperationStatus::Skipped); // b.exe hash mismatch
    assert!(log.operations[1].reason.as_deref().unwrap().contains("changed after planning"));
    assert_eq!(log.operations[2].status, OperationStatus::Applied); // c.msi (3010)
    assert!(log.operations[2].reboot_required);
    assert_eq!(
        log.operations[2].verified_state.as_deref(),
        Some("registered: Mock App C")
    );
    assert_eq!(log.operations[3].status, OperationStatus::Applied); // d.msi (independent)
    assert_eq!(
        log.operations[3].verified_state.as_deref(),
        Some("no new Uninstall entry detected")
    );
    assert_eq!(log.operations[4].status, OperationStatus::DeferredReboot); // e.msi deferred

    // Non-interactive guard for install command.
    let dir = std::env::temp_dir().join(format!("wi-start-tool-inst-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let fs_storage = FileStorage::new(dir.clone());
    let mock_state = MockBackend::new(sys, RegSnapshot::Absent);
    assert_eq!(
        run_with_deps(
            ["install", "--file", "a.msi"].map(String::from),
            &mock_state,
            &fs_storage,
            false
        ),
        EXIT_NON_INTERACTIVE
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn appx_batch_evaluation_and_policy_value_conflicts_and_per_file_install_args() {
    let all = vec![AppxPackageInfo {
        name: "Microsoft.GamingApp".into(),
        package_full_name: "Microsoft.GamingApp_1_x64__8wekyb3d8bbwe".into(),
        package_family_name: "Microsoft.GamingApp_8wekyb3d8bbwe".into(),
        non_removable: false,
    }];
    let batch = evaluate_batch(&["Microsoft.GamingApp", "Microsoft.Copilot", "microsoft.gamingapp"], &all);
    assert!(matches!(
        batch.get("Microsoft.GamingApp"),
        Some(AppxInspectResult::Removable { .. })
    ));
    assert_eq!(batch.get("Microsoft.Copilot"), Some(&AppxInspectResult::NotInstalled));
    assert_eq!(batch.get("microsoft.gamingapp"), Some(&AppxInspectResult::NotInstalled));

    assert!(policy_value_conflicts(1, Some(1)));
    assert!(!policy_value_conflicts(0, Some(1)));
    assert!(policy_value_conflicts(0, Some(0)));
    assert!(!policy_value_conflicts(1, Some(0)));
    assert!(policy_value_conflicts(0, None));
    assert!(policy_value_conflicts(3, None));

    let parsed = parse_args(
        [
            "install",
            "--file",
            "a.msi",
            "--file",
            "b.exe",
            "--exe-args",
            "/VERYSILENT /NORESTART",
            "--requires-reboot-before",
            "--file",
            "c.exe",
            "--exe-args",
            "/S",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        parsed,
        Command::Install {
            items: vec![
                InstallArg {
                    path: "a.msi".into(),
                    exe_args: vec![],
                    requires_reboot_before: false,
                },
                InstallArg {
                    path: "b.exe".into(),
                    exe_args: vec!["/VERYSILENT".into(), "/NORESTART".into()],
                    requires_reboot_before: true,
                },
                InstallArg {
                    path: "c.exe".into(),
                    exe_args: vec!["/S".into()],
                    requires_reboot_before: false,
                },
            ],
        }
    );
    assert!(parse_args(["install", "--exe-args", "/S", "--file", "a.exe"].map(String::from)).is_err());
    assert!(parse_args(["install", "--requires-reboot-before", "--file", "a.exe"].map(String::from)).is_err());

    // latest_applied_log ignores non-rollbackable logs (e.g. install logs with no previous_value).
    let dir = std::env::temp_dir().join(format!("wi-start-tool-latest-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let storage = FileStorage::new(dir.clone());
    let rollbackable = RunLog {
        schema_version: 1,
        plan_id: "plan-privacy-1".into(),
        started_at_unix: 10,
        finished_at_unix: Some(11),
        operations: vec![wi_start_tool::core::OperationResult {
            action_id: "privacy-advertising-id".into(),
            status: OperationStatus::Applied,
            reason: None,
            exit_code: None,
            reboot_required: false,
            previous_value: Some(serde_json::json!({"kind": "absent"})),
            verified_state: Some("disabled (0)".into()),
        }],
    };
    let install_only = RunLog {
        schema_version: 1,
        plan_id: "plan-install-2".into(),
        started_at_unix: 20,
        finished_at_unix: Some(21),
        operations: vec![wi_start_tool::core::OperationResult {
            action_id: "install:a.msi".into(),
            status: OperationStatus::Applied,
            reason: None,
            exit_code: Some(0),
            reboot_required: false,
            previous_value: None,
            verified_state: Some("registered: A".into()),
        }],
    };
    storage.save_log(&rollbackable).unwrap();
    storage.save_log(&install_only).unwrap();
    assert_eq!(
        detect_exe_framework_from_bytes(b"...Inno Setup Setup Data (6.2)..."),
        Some(ExeFramework::InnoSetup)
    );
    assert_eq!(
        detect_exe_framework_from_bytes(b"...NullsoftInst..."),
        Some(ExeFramework::Nsis)
    );
    assert_eq!(
        detect_exe_framework_from_bytes(b"....wixburn..."),
        Some(ExeFramework::WixBurn)
    );
    assert_eq!(detect_exe_framework_from_bytes(b"plain unknown binary"), None);

    let tmp_inno = std::env::temp_dir().join(format!("wi-inno-test-{}.exe", std::process::id()));
    std::fs::write(&tmp_inno, b"MZ...padding...Inno Setup Setup Data...").unwrap();
    let (_, inno_args) = resolve_silent_args(&tmp_inno, &[]).unwrap();
    assert_eq!(inno_args, vec!["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
    let _ = std::fs::remove_file(&tmp_inno);

    assert_eq!(
        storage.latest_applied_log().unwrap().map(|l| l.plan_id),
        Some("plan-privacy-1".into())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hardware_json_parsing_formatting_and_cli_parse() {
    let raw = r#"{
        "board": {"manufacturer":"Gigabyte","product":"B850M","version":"1.0","bios_vendor":"AMI","bios_version":"F12d","bios_date":"2026-09-23"},
        "cpus": [{"name":"Ryzen 7 9700X","manufacturer":"AMD","cores":8,"threads":16,"max_clock_mhz":3800}],
        "ram": [{"manufacturer":"G.Skill","part_number":"F5","capacity_bytes":17179869184,"speed_mhz":6000}],
        "disks": [{"model":"XPG","bus_type":"NVMe","media_type":"SSD","size_bytes":1000204886016,"firmware":"1.0"}],
        "problem_devices": [{"name":"Unknown PCI","class":"Unknown","manufacturer":"","status":"Error","problem_code":28,"instance_id":"PCI\\VEN_1234","hardware_ids":["PCI\\VEN_1234&DEV_5678"]}],
        "key_drivers": [
            {"device_class":"DISPLAY","device_name":"RTX 5070","manufacturer":"NVIDIA","provider":"NVIDIA","version":"32.0.16.2147","date":"2026-10-01","hardware_id":"PCI\\VEN_10DE"},
            {"device_class":"MEDIA","device_name":"HD Audio","manufacturer":"Microsoft","provider":"Microsoft","version":"10.0.26100","date":"2026-08-01","hardware_id":"HDAUDIO\\FUNC_01"}
        ],
        "devices": [
            {"instance_id":"PCI\\VEN_1234\\A","name":"Shared Adapter","class":"Other","manufacturer":"Vendor","hardware_ids":["PCI\\VEN_1234&DEV_5678"],"compatible_ids":["PCI\\CC_0200"],"status":"Error","problem_code":28,"installed_driver":null},
            {"instance_id":"PCI\\VEN_1234\\B","name":"Shared Adapter","class":"Other","manufacturer":"Vendor","hardware_ids":["PCI\\VEN_1234&DEV_5678"],"compatible_ids":[],"status":"OK","problem_code":0,"installed_driver":{"provider":"Microsoft","version":"1.0","date":"2026-10-01","inf_name":"net.inf","manufacturer":"Microsoft"}},
            {"instance_id":"UEFI\\RES_1234","name":"System Firmware","class":"Firmware","manufacturer":"Microsoft","hardware_ids":["UEFI\\RES_1234"],"compatible_ids":[],"status":"OK","problem_code":0,"installed_driver":null}
        ],
        "inventory_errors": ["Signed driver inventory unavailable"]
    }"#;
    let report = parse_hardware_json(raw).unwrap();
    assert_eq!(report.cpus.len(), 1);
    assert_eq!(report.problem_devices.len(), 1);
    assert_eq!(report.problem_devices[0].problem_code, 28);
    assert_eq!(report.devices.len(), 3);
    assert_eq!(report.devices[0].name, "Shared Adapter");
    assert_eq!(report.devices[1].name, "Shared Adapter");
    assert_eq!(report.devices[0].class, "Other");
    assert!(report.devices[0].installed_driver.is_none());
    assert_eq!(
        report.devices[1]
            .installed_driver
            .as_ref()
            .unwrap()
            .provider,
        "Microsoft"
    );
    assert!(!device_is_firmware(&report.devices[0]));
    assert!(device_is_firmware(&report.devices[2]));
    assert!(device_is_problematic(&report.devices[0]));
    assert_eq!(report.inventory_errors, ["Signed driver inventory unavailable"]);
    let legacy = parse_hardware_json(r#"{"board":{"product":"Legacy board"}}"#).unwrap();
    assert!(legacy.devices.is_empty());
    let singleton = parse_hardware_json(
        r#"{"cpus":{"name":"Runner CPU"},"devices":{"instance_id":"PCI\\ONE","name":"One device","hardware_ids":"PCI\\ONE"},"inventory_errors":"PnP detail unavailable"}"#,
    )
    .unwrap();
    assert_eq!(singleton.cpus.len(), 1);
    assert_eq!(singleton.devices.len(), 1);
    assert_eq!(singleton.devices[0].hardware_ids, ["PCI\\ONE"]);
    assert_eq!(singleton.inventory_errors, ["PnP detail unavailable"]);
    let wrapped_compatible = parse_hardware_json(
        r#"{"devices":{"instance_id":"PCI\\ONE","name":"One device","compatible_ids":{"Value":"PCI\\COMPATIBLE"}}}"#,
    )
    .unwrap();
    assert_eq!(wrapped_compatible.devices[0].compatible_ids, ["PCI\\COMPATIBLE"]);
    let empty_compatible = parse_hardware_json(
        r#"{"devices":{"instance_id":"PCI\\ONE","name":"One device","compatible_ids":{}}}"#,
    )
    .unwrap();
    assert!(empty_compatible.devices[0].compatible_ids.is_empty());
    let empty_hardware = parse_hardware_json(
        r#"{"devices":{"instance_id":"ROOT\\VIRTUAL","name":"Virtual device","hardware_ids":{}}}"#,
    )
    .unwrap();
    assert!(empty_hardware.devices[0].hardware_ids.is_empty());
    let malformed = r#"{"devices":{"instance_id":"PCI\\ONE","name":"One device","hardware_ids":{"value":"PCI\\ONE","unexpected":true}}}"#;
    let error = parse_hardware_json(malformed).unwrap_err().to_string();
    assert!(error.contains("hardware_ids"), "unexpected error: {error}");
    assert!(is_generic_microsoft_driver("Microsoft"));
    assert!(!is_generic_microsoft_driver("NVIDIA"));
    let text = format_hardware_human(&report);
    assert!(text.contains("B850M"));
    assert!(text.contains("PCI\\VEN_1234&DEV_5678"));
    assert!(text.contains("[MS]"));
    assert_eq!(
        parse_args(["hardware", "--json"].map(String::from)).unwrap(),
        Command::Hardware { json: true }
    );
}

#[test]
fn driver_process_exit_leaves_visible_lock_and_journal() {
    const KEY: &str = "WI_TEST_CRASH_ROOT";
    if let Some(dir) = std::env::var_os(KEY) {
        let storage = FileStorage::new(dir.into());
        let _lock = storage.acquire_driver_lock().unwrap();
        storage.save_driver_log(&DriverLog {
            schema_version: DRIVER_LOG_SCHEMA_VERSION,
            plan_id: "interrupted-driver".into(),
            started_at_unix: 1,
            finished_at_unix: None,
            restore_point_sequence: Some(12),
            operations: vec![],
        }).unwrap();
        std::process::exit(42);
    }
    let dir = std::env::temp_dir().join(format!("wi-interrupt-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "driver_process_exit_leaves_visible_lock_and_journal"])
        .env(KEY, &dir).status().unwrap();
    assert_eq!(result.code(), Some(42));
    let storage = FileStorage::new(dir.clone());
    assert!(storage.acquire_driver_lock().is_err());
    assert_eq!(storage.find_interrupted_driver_logs().unwrap()[0].restore_point_sequence, Some(12));
    std::fs::remove_dir_all(dir).unwrap();
}
