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
        if let Some(reason) = &action.skip_reason {
            out.push_str(&format!(" ({reason})"));
        }
    }
    out
}
