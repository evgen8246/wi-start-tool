use crate::{
    core::{DriverLog, HardwareReport},
    storage::FileStorage,
};

pub(super) fn review(
    storage: &FileStorage,
    report: &HardwareReport,
) -> Result<Vec<String>, String> {
    let logs = storage.pending_reboots()?;
    if logs.is_empty() {
        return Ok(vec![]);
    }
    let output=std::process::Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command","([DateTimeOffset](Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).LastBootUpTime).ToUnixTimeSeconds()"]).output().map_err(|e|e.to_string())?;
    let boot = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u64>()
        .map_err(|_| "Не удалось определить время запуска Windows")?;
    let mut lines = Vec::new();
    for log in logs {
        let path = storage
            .driver_log_path(&log.plan_id)
            .with_extension("reboot-review-v2");
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(saved) = serde_json::from_slice::<Vec<String>>(&bytes) {
                lines.extend(saved);
                continue;
            }
        }
        let review = compare(std::slice::from_ref(&log), report, boot);
        if log.finished_at_unix.is_some_and(|end| boot > end)
            && !review.is_empty()
            && !review
                .iter()
                .any(|line| line.ends_with("состояние не подтверждено"))
        {
            let data = serde_json::to_vec_pretty(&review).map_err(|error| error.to_string())?;
            crate::storage::write_atomic(&path, &data)?;
        }
        lines.extend(review);
    }
    Ok(lines)
}

fn compare(logs: &[DriverLog], report: &HardwareReport, boot: u64) -> Vec<String> {
    let mut lines = vec![];
    for log in logs {
        let Some(end) = log.finished_at_unix else {
            continue;
        };
        for op in log.operations.iter().filter(|op| op.reboot_required) {
            for id in &op.target_instance_ids {
                let version = |devices: &[crate::core::HardwareDevice]| {
                    devices
                        .iter()
                        .find(|d| d.instance_id.eq_ignore_ascii_case(id))
                        .and_then(|d| d.installed_driver.as_ref())
                        .map(|d| d.version.clone())
                        .unwrap_or_default()
                };
                let old = version(&op.before);
                let now = version(&report.devices);
                let mut matches = report
                    .devices
                    .iter()
                    .filter(|d| d.instance_id.eq_ignore_ascii_case(id));
                let healthy = matches.next().is_some_and(|d| {
                    d.problem_code == Some(0) && d.status.as_deref() == Some("OK")
                }) && matches.next().is_none();
                let state = if boot <= end {
                    "ожидается перезагрузка"
                } else if healthy && report.inventory_errors.is_empty()
                    && op.target_driver_version.as_deref().is_some_and(|target| {
                        crate::core::valid_driver_version(target) && target == now
                    }) {
                    "целевая версия подтверждена"
                } else {
                    "состояние не подтверждено"
                };
                lines.push(format!(
                    "Сверка после установки {} · {id} · {old} → {now} · {state}",
                    log.plan_id
                ));
            }
        }
    }
    lines
}

#[test]
fn boot_and_device_identity_are_required() {
    use crate::core::*;
    use crate::platform::windows::hardware::parse_hardware_json;
    let report=parse_hardware_json(r#"{"devices":[{"instance_id":"pci1","status":"OK","problem_code":0,"installed_driver":{"version":"2.0.0.0"}}]}"#).unwrap();
    let mut before = report.devices.clone();
    before[0].installed_driver.as_mut().unwrap().version = "1".into();
    let logs = [DriverLog {
        schema_version: 1,
        plan_id: "test".into(),
        started_at_unix: 1,
        finished_at_unix: Some(10),
        restore_point_sequence: Some(1),
        operations: vec![DriverOperation {
            update_id: "update".into(),
            revision: 1,
            source: DriverSource::WindowsUpdate,
            target_instance_ids: vec!["PCI1".into(), "PCI2".into()],
            status: DriverOperationStatus::Succeeded,
            file_sha256: vec![],
            hresult: Some(0),
            reboot_required: true,
            reason: None,
            before,
            after: report.devices.clone(),
            target_driver_version: Some("2.0.0.0".into()),
        }],
    }];
    assert!(compare(&logs, &report, 9)[0].contains("ожидается"));
    let lines = compare(&logs, &report, 11);
    assert!(lines[0].contains("целевая версия подтверждена"));
    assert!(lines[1].contains("не подтверждено"));
    let mut different = report.clone();
    different.devices[0].installed_driver.as_mut().unwrap().version = "3".into();
    assert!(compare(&logs, &different, 11)[0].contains("состояние не подтверждено"));
    let mut unknown = logs.clone();
    unknown[0].operations[0].target_driver_version = None;
    assert!(compare(&unknown, &report, 11)[0].contains("состояние не подтверждено"));
}
