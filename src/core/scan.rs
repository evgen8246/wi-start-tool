use crate::core::model::{ActionScan, Catalog, ScanResult, SystemInfo, SCAN_SCHEMA_VERSION};

pub trait SystemProbe {
    fn detect_system(&self) -> Result<SystemInfo, String>;
}

/// Read-only scan bound to the detected OS build and current user SID.
pub fn run_scan(probe: &dyn SystemProbe, catalog: &Catalog) -> Result<ScanResult, String> {
    let system = probe.detect_system()?;
    let target_ok = system.is_supported_v1_target();

    let actions = catalog
        .actions
        .iter()
        .map(|action| {
            let (applicable, skip_reason) = if !target_ok {
                (
                    false,
                    Some(format!(
                        "unsupported target: {} {} {} ({})",
                        system.os_name,
                        system.edition_id,
                        system.architecture,
                        system.full_build()
                    )),
                )
            } else {
                (false, Some("handler not implemented yet".to_string()))
            };

            ActionScan {
                action_id: action.id.clone(),
                applicable,
                current_state: "unknown".to_string(),
                skip_reason,
                estimated_bytes: None,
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
