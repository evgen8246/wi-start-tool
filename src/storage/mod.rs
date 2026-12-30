use crate::core::model::{Catalog, Plan, RunLog, ScanResult};
use crate::core::model::{
    CATALOG_SCHEMA_VERSION, PLAN_SCHEMA_VERSION, RUN_LOG_SCHEMA_VERSION, SCAN_SCHEMA_VERSION,
};

pub const EMBEDDED_CATALOG_JSON: &str = include_str!("../../catalog/catalog.json");

pub fn load_embedded_catalog() -> Result<Catalog, String> {
    parse_catalog(EMBEDDED_CATALOG_JSON)
}

pub fn parse_catalog(json: &str) -> Result<Catalog, String> {
    let catalog: Catalog =
        serde_json::from_str(json).map_err(|e| format!("invalid catalog JSON: {e}"))?;
    check_schema("catalog", catalog.schema_version, CATALOG_SCHEMA_VERSION)?;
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

fn check_schema(kind: &str, got: u32, expected: u32) -> Result<(), String> {
    if got != expected {
        return Err(format!(
            "unsupported {kind} schema_version {got}, expected {expected}"
        ));
    }
    Ok(())
}
