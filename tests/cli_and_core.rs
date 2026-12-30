use wi_start_tool::cli::{
    parse_args, run_with_probe, Command, EXIT_NON_INTERACTIVE, EXIT_NOT_IMPLEMENTED, EXIT_OK,
    EXIT_USAGE,
};
use wi_start_tool::core::{
    format_scan_human, run_scan, Action, ActionCategory, ActionScope, Catalog, OperationResult,
    OperationStatus, Plan, PlanItem, Reversibility, RunLog, SystemInfo, SystemProbe,
    CATALOG_SCHEMA_VERSION, PLAN_SCHEMA_VERSION, RUN_LOG_SCHEMA_VERSION,
};
use wi_start_tool::platform::windows::os_name_from_build;
use wi_start_tool::storage::{
    load_embedded_catalog, parse_catalog, parse_plan, parse_run_log, parse_scan_result,
};

struct MockProbe(SystemInfo);

impl SystemProbe for MockProbe {
    fn detect_system(&self) -> Result<SystemInfo, String> {
        Ok(self.0.clone())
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

#[test]
fn os_name_uses_build_number_not_product_name() {
    assert_eq!(os_name_from_build(19045), "Windows 10");
    assert_eq!(os_name_from_build(21999), "Windows 10");
    assert_eq!(os_name_from_build(22000), "Windows 11");
    assert_eq!(os_name_from_build(26300), "Windows 11");
}

#[test]
fn embedded_catalog_and_models_roundtrip_with_schema_version() {
    let embedded = load_embedded_catalog().expect("embedded catalog should parse");
    assert_eq!(embedded.schema_version, CATALOG_SCHEMA_VERSION);

    let catalog = Catalog {
        schema_version: CATALOG_SCHEMA_VERSION,
        catalog_version: 1,
        actions: vec![Action {
            id: "privacy-advertising-id".to_string(),
            version: 1,
            title: "Disable Advertising ID".to_string(),
            category: ActionCategory::Privacy,
            scope: ActionScope::CurrentUser,
            requires_admin: false,
            impact: "Disables advertising ID tracking".to_string(),
            reversibility: Reversibility::Reversible,
            handler: "registry_toggle".to_string(),
            package_id: None,
            reinstall_hint: None,
        }],
    };
    let catalog_json = serde_json::to_string(&catalog).unwrap();
    assert_eq!(parse_catalog(&catalog_json).unwrap(), catalog);

    let scan = run_scan(&MockProbe(sample_win11_pro()), &catalog).unwrap();
    assert!(scan.system.is_supported_v1_target());
    assert_eq!(scan.actions.len(), 1);
    assert!(!scan.actions[0].applicable);
    let scan_json = serde_json::to_string(&scan).unwrap();
    assert_eq!(parse_scan_result(&scan_json).unwrap(), scan);
    let summary = format_scan_human(&scan);
    assert!(summary.contains("OS: Windows 11 Professional 26H2 (26300.10251)"));
    assert!(summary.contains("privacy-advertising-id [skipped]: unknown"));

    let plan = Plan {
        schema_version: PLAN_SCHEMA_VERSION,
        catalog_version: 1,
        plan_id: "plan-1".to_string(),
        target_build: "26300.10251".to_string(),
        target_user_sid: scan.system.user_sid.clone(),
        items: vec![PlanItem {
            action_id: "privacy-advertising-id".to_string(),
            order: 0,
            observed_state: "enabled".to_string(),
            requires_admin: false,
            reversibility: Reversibility::Reversible,
            installer_path: None,
            installer_sha256: None,
            publisher: None,
            args: vec![],
        }],
    };
    let plan_json = serde_json::to_string(&plan).unwrap();
    assert_eq!(parse_plan(&plan_json).unwrap(), plan);

    let log = RunLog {
        schema_version: RUN_LOG_SCHEMA_VERSION,
        plan_id: "plan-1".to_string(),
        started_at_unix: 1,
        finished_at_unix: Some(2),
        operations: vec![OperationResult {
            action_id: "privacy-advertising-id".to_string(),
            status: OperationStatus::Applied,
            reason: None,
            exit_code: None,
            reboot_required: false,
            previous_value: Some(serde_json::json!(1)),
            verified_state: Some("disabled".to_string()),
        }],
    };
    let log_json = serde_json::to_string(&log).unwrap();
    assert_eq!(parse_run_log(&log_json).unwrap(), log);
}

#[test]
fn unsupported_schema_version_is_rejected() {
    let bad = r#"{"schema_version":99,"catalog_version":1,"actions":[]}"#;
    let err = parse_catalog(bad).unwrap_err();
    assert!(err.contains("schema_version 99"));
}

#[test]
fn cli_parsing_and_exit_codes() {
    assert_eq!(parse_args(["scan", "--json"].map(String::from)).unwrap(), Command::Scan { json: true });
    assert_eq!(parse_args(["apply", "--plan", "p.json"].map(String::from)).unwrap(), Command::Apply { plan_path: Some("p.json".into()) });
    assert!(parse_args(["bogus"].map(String::from)).is_err());

    let probe = MockProbe(sample_win11_pro());
    assert_eq!(run_with_probe(["scan", "--json"].map(String::from), &probe, false), EXIT_OK);
    assert_eq!(run_with_probe(["bogus"].map(String::from), &probe, false), EXIT_USAGE);
    assert_eq!(run_with_probe(["plan"].map(String::from), &probe, false), EXIT_NOT_IMPLEMENTED);
    assert_eq!(run_with_probe(["apply"].map(String::from), &probe, false), EXIT_NON_INTERACTIVE);
    assert_eq!(run_with_probe(["rollback"].map(String::from), &probe, false), EXIT_NON_INTERACTIVE);
    assert_eq!(run_with_probe(["apply"].map(String::from), &probe, true), EXIT_NOT_IMPLEMENTED);
}
