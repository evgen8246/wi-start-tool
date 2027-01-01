use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::model::{HardwareDevice, SystemInfo};

pub const DRIVER_PLAN_SCHEMA_VERSION: u32 = 1;
pub const DRIVER_LOG_SCHEMA_VERSION: u32 = 1;

pub fn valid_driver_version(version: &str) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    parts.len() == 4 && parts.iter().all(|part| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) && part.parse::<u16>().is_ok()
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateIdentity {
    pub update_id: String,
    pub revision: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverDevice {
    pub instance_id: String,
    pub hardware_ids: Vec<String>,
    pub class: String,
    pub model: String,
    pub provider: String,
    pub version: String,
    pub date: String,
    pub inf_name: String,
    pub problem_code: Option<u32>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverUpdate {
    pub identity: UpdateIdentity,
    pub title: String,
    pub devices: Vec<DriverDevice>,
    pub components: Vec<DriverUpdate>,
    pub firmware_class: bool,
    pub downloaded: bool,
    pub eula_accepted: bool,
    #[serde(default)]
    pub eula_text: Option<String>,
    pub max_download_bytes: Option<u64>,
    pub reboot_behavior: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WuaSearchResult {
    pub result_code: i32,
    pub warnings: Vec<String>,
    pub updates: Vec<DriverUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheManifestEntry {
    pub identity: UpdateIdentity,
    pub relative_path: String,
    pub bytes: u64,
    pub sha256: String,
    pub catalog_verified: bool,
    pub publisher: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePoint {
    pub sequence: u32,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceMatch {
    ExactInstance(String),
    HardwareIds(String),
    Ambiguous(Vec<String>),
    NoMatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DriverSource {
    WindowsUpdate,
    Vendor { name: String },
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverPackageDescriptor {
    pub path: String,
    pub expected_publisher: String,
    pub sha256: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverPlanItem {
    pub order: u32,
    pub source: DriverSource,
    pub candidate: DriverUpdate,
    pub targets: Vec<HardwareDevice>,
    #[serde(default)]
    pub manual_package: Option<DriverPackageDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverPlan {
    pub schema_version: u32,
    pub plan_id: String,
    pub target_build: String,
    pub target_user_sid: String,
    pub items: Vec<DriverPlanItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverOperationStatus {
    Pending,
    InProgress,
    Succeeded,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverOperation {
    pub update_id: String,
    pub revision: u32,
    pub source: DriverSource,
    pub target_instance_ids: Vec<String>,
    pub status: DriverOperationStatus,
    pub file_sha256: Vec<String>,
    pub hresult: Option<i32>,
    pub reboot_required: bool,
    pub reason: Option<String>,
    pub before: Vec<HardwareDevice>,
    pub after: Vec<HardwareDevice>,
    #[serde(default)]
    pub target_driver_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverLog {
    pub schema_version: u32,
    pub plan_id: String,
    pub started_at_unix: u64,
    pub finished_at_unix: Option<u64>,
    pub restore_point_sequence: Option<u32>,
    pub operations: Vec<DriverOperation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverExecutionContext {
    pub system: SystemInfo,
    pub inventory: Vec<HardwareDevice>,
    pub search: WuaSearchResult,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverInstallOutcome {
    pub succeeded: bool,
    pub file_sha256: Vec<String>,
    pub hresult: Option<i32>,
    pub reboot_required: bool,
    pub reason: Option<String>,
    pub after: Vec<HardwareDevice>,
    pub target_driver_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePointEvidence {
    pub sequence: u32,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverQueueProgress {
    ValidatingPlan,
    VerifyingSources,
    CreatingRestorePoint,
    Installing { order: u32, total: u32, title: String },
    SavingJournal,
    Completed,
}

pub trait DriverQueueBackend {
    fn current_context(&self, needs_wua: bool) -> Result<DriverExecutionContext, String>;
    fn verify_source(&self, item: &DriverPlanItem) -> Result<(), String>;
    fn create_restore_point(&self, description: &str) -> Result<RestorePointEvidence, String>;
    fn install(&self, item: &DriverPlanItem) -> Result<DriverInstallOutcome, String>;
}

pub trait DriverQueueStorage {
    fn acquire_driver_lock(&self) -> Result<Box<dyn std::any::Any>, String>;
    fn ensure_new_driver_run(&self, _plan_id: &str) -> Result<(), String> { Ok(()) }
    fn save_driver_plan(&self, plan: &DriverPlan) -> Result<(), String>;
    fn save_driver_log(&self, log: &DriverLog) -> Result<(), String>;
}

pub fn apply_driver_plan(
    backend: &dyn DriverQueueBackend,
    storage: &dyn DriverQueueStorage,
    plan: &DriverPlan,
    confirmed: bool,
) -> Result<(DriverLog, bool), String> {
    apply_driver_plan_with_progress(backend, storage, plan, confirmed, |_| {})
}

pub fn apply_driver_plan_with_progress(
    backend: &dyn DriverQueueBackend,
    storage: &dyn DriverQueueStorage,
    plan: &DriverPlan,
    confirmed: bool,
    mut progress: impl FnMut(DriverQueueProgress),
) -> Result<(DriverLog, bool), String> {
    if !confirmed {
        return Err("driver plan was not confirmed".to_string());
    }
    progress(DriverQueueProgress::ValidatingPlan);
    let _lock = storage.acquire_driver_lock()?;
    storage.ensure_new_driver_run(&plan.plan_id)?;
    let needs_wua = plan.items.iter().any(|item| item.source == DriverSource::WindowsUpdate);
    let context = backend.current_context(needs_wua)?;
    validate_driver_plan(plan, &context.system, &context.inventory, &context.search)?;
    if !context.system.is_elevated {
        return Err("driver installation requires an elevated administrator session".to_string());
    }
    storage.save_driver_plan(plan)?;
    let mut log = DriverLog {
        schema_version: DRIVER_LOG_SCHEMA_VERSION,
        plan_id: plan.plan_id.clone(),
        started_at_unix: unix_now(),
        finished_at_unix: None,
        restore_point_sequence: None,
        operations: plan
            .items
            .iter()
            .map(|item| DriverOperation {
                update_id: item.candidate.identity.update_id.clone(),
                revision: item.candidate.identity.revision,
                source: item.source.clone(),
                target_instance_ids: item
                    .targets
                    .iter()
                    .map(|target| target.instance_id.clone())
                    .collect(),
                status: DriverOperationStatus::Pending,
                file_sha256: Vec::new(),
                hresult: None,
                reboot_required: false,
                reason: None,
                before: item.targets.clone(),
                after: Vec::new(),
                target_driver_version: None,
            })
            .collect(),
    };
    storage.save_driver_log(&log)?;

    progress(DriverQueueProgress::VerifyingSources);
    let mut source_errors = Vec::with_capacity(plan.items.len());
    for item in &plan.items {
        source_errors.push(backend.verify_source(item).err());
    }
    let mut ready_items = Vec::new();
    for (index, error) in source_errors.into_iter().enumerate() {
        if let Some(error) = error {
            log.operations[index].status = DriverOperationStatus::Skipped;
            log.operations[index].reason = Some(format!("source verification failed: {error}"));
        } else {
            ready_items.push(index);
        }
    }
    if ready_items.is_empty() {
        log.finished_at_unix = Some(unix_now());
        storage.save_driver_log(&log)?;
        return Ok((log, false));
    }
    progress(DriverQueueProgress::CreatingRestorePoint);
    let description = format!("wi-start-tool driver plan {}", plan.plan_id);
    let restore_point = match backend.create_restore_point(&description) {
        Ok(point) => point,
        Err(error) => {
            let reason = format!("restore point could not be verified: {error}");
            for index in ready_items {
                log.operations[index].status = DriverOperationStatus::Skipped;
                log.operations[index].reason = Some(reason.clone());
            }
            log.finished_at_unix = Some(unix_now());
            storage.save_driver_log(&log)?;
            return Err(format!("driver queue blocked because the {reason}"));
        }
    };
    if restore_point.sequence == 0 || restore_point.description != description {
        for index in ready_items {
            log.operations[index].status = DriverOperationStatus::Skipped;
            log.operations[index].reason =
                Some("restore point was not uniquely verified".to_string());
        }
        log.finished_at_unix = Some(unix_now());
        storage.save_driver_log(&log)?;
        return Err("driver queue blocked because the restore point was not uniquely verified".into());
    }
    log.restore_point_sequence = Some(restore_point.sequence);
    storage.save_driver_log(&log)?;
    for index in ready_items {
        let item = &plan.items[index];
        log.operations[index].status = DriverOperationStatus::InProgress;
        storage.save_driver_log(&log)?;
        progress(DriverQueueProgress::Installing {
            order: item.order + 1,
            total: plan.items.len() as u32,
            title: item.candidate.title.clone(),
        });
        let operation = &mut log.operations[index];
        match backend.install(item) {
            Ok(outcome) => {
                operation.status = if outcome.succeeded {
                    DriverOperationStatus::Succeeded
                } else {
                    DriverOperationStatus::Failed
                };
                operation.file_sha256 = outcome.file_sha256;
                operation.hresult = outcome.hresult;
                operation.reboot_required = outcome.reboot_required;
                operation.reason = outcome.reason;
                operation.after = outcome.after;
                operation.target_driver_version = outcome.target_driver_version;
            }
            Err(error) => {
                operation.status = DriverOperationStatus::Failed;
                operation.reason = Some(error);
            }
        }
        storage.save_driver_log(&log)?;
    }
    log.finished_at_unix = Some(unix_now());
    let reboot_required = log
        .operations
        .iter()
        .any(|operation| operation.reboot_required);
    progress(DriverQueueProgress::SavingJournal);
    storage.save_driver_log(&log)?;
    progress(DriverQueueProgress::Completed);
    Ok((log, reboot_required))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn driver_plan_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("driver-{nanos}-{}", std::process::id())
}

fn identity_matches(left: &UpdateIdentity, right: &UpdateIdentity) -> bool {
    left.revision == right.revision && left.update_id.eq_ignore_ascii_case(&right.update_id)
}

fn flatten_updates<'a>(updates: &'a [DriverUpdate], out: &mut Vec<&'a DriverUpdate>) {
    for update in updates {
        out.push(update);
        flatten_updates(&update.components, out);
    }
}

pub fn build_driver_plan(
    system: &SystemInfo,
    inventory: &[HardwareDevice],
    search: &WuaSearchResult,
    selected: &[UpdateIdentity],
) -> Result<DriverPlan, String> {
    validate_wua_search(search)?;
    if selected.is_empty() {
        return Err("no driver updates selected".to_string());
    }
    let mut available = Vec::new();
    flatten_updates(&search.updates, &mut available);
    let mut seen_updates = HashSet::new();
    let mut used_devices = HashSet::new();
    let mut items = Vec::with_capacity(selected.len());
    for (order, identity) in selected.iter().enumerate() {
        let selection_key = (identity.update_id.to_ascii_uppercase(), identity.revision);
        if !seen_updates.insert(selection_key) {
            return Err("driver update selection contains a duplicate revision".to_string());
        }
        if identity.update_id.trim().is_empty() || identity.revision == 0 {
            return Err("selected driver has an incomplete update identity".to_string());
        }
        let matches: Vec<_> = available
            .iter()
            .copied()
            .filter(|candidate| identity_matches(&candidate.identity, identity))
            .collect();
        let candidate = match matches.as_slice() {
            [candidate] => *candidate,
            [] => return Err("selected driver revision is no longer available".to_string()),
            _ => return Err("selected update identity is ambiguous".to_string()),
        };
        if update_contains_firmware(candidate) {
            return Err(format!("{} includes Firmware or UEFI", candidate.title));
        }
        if candidate.devices.is_empty() {
            return Err(format!("{} has no target device metadata", candidate.title));
        }
        let mut targets = Vec::new();
        for update_device in &candidate.devices {
            let instance_id = match match_update_device(update_device, inventory) {
                DeviceMatch::ExactInstance(id) | DeviceMatch::HardwareIds(id) => id,
                DeviceMatch::Ambiguous(_) => {
                    return Err(format!("{} maps to multiple devices", candidate.title));
                }
                DeviceMatch::NoMatch => {
                    return Err(format!("{} has no matching device", candidate.title));
                }
            };
            let target = inventory
                .iter()
                .find(|device| device.instance_id == instance_id)
                .ok_or_else(|| format!("{} target device disappeared", candidate.title))?;
            if device_is_firmware(target) {
                return Err(format!(
                    "{} targets a Firmware or UEFI device",
                    candidate.title
                ));
            }
            if !used_devices.insert(target.instance_id.to_ascii_uppercase()) {
                return Err(format!(
                    "multiple selected updates target {}",
                    target.instance_id
                ));
            }
            targets.push(target.clone());
        }
        items.push(DriverPlanItem {
            order: order as u32,
            source: DriverSource::WindowsUpdate,
            candidate: candidate.clone(),
            targets,
            manual_package: None,
        });
    }
    Ok(DriverPlan {
        schema_version: DRIVER_PLAN_SCHEMA_VERSION,
        plan_id: driver_plan_id(),
        target_build: system.full_build(),
        target_user_sid: system.user_sid.clone(),
        items,
    })
}

pub fn build_manual_driver_plan(
    system: &SystemInfo,
    inventory: &[HardwareDevice],
    target_instance_id: &str,
    package: DriverPackageDescriptor,
) -> Result<DriverPlan, String> {
    if package.path.trim().is_empty()
        || package.expected_publisher.trim().is_empty()
        || !is_sha256(&package.sha256)
    {
        return Err("manual driver package needs a path, publisher, and SHA-256".into());
    }
    if path_indicates_firmware(&package.path) {
        return Err("manual driver package is Firmware, BIOS, or UEFI".into());
    }
    let matches: Vec<_> = inventory
        .iter()
        .filter(|device| device.instance_id.eq_ignore_ascii_case(target_instance_id))
        .collect();
    let [target] = matches.as_slice() else {
        return Err("manual driver target is missing or ambiguous".into());
    };
    if device_is_firmware(target) {
        return Err("manual driver target is Firmware or UEFI".into());
    }
    let candidate = DriverUpdate {
        identity: UpdateIdentity {
            update_id: format!("manual:{}", package.sha256.to_ascii_uppercase()),
            revision: 1,
        },
        title: format!(
            "Manual driver package: {}",
            package.path.rsplit(['/', '\\']).next().unwrap_or(&package.path)
        ),
        devices: vec![DriverDevice {
            instance_id: target.instance_id.clone(),
            hardware_ids: target.hardware_ids.clone(),
            class: target.class.clone(),
            model: target.name.clone(),
            provider: package.expected_publisher.clone(),
            version: String::new(),
            date: String::new(),
            inf_name: String::new(),
            problem_code: target.problem_code,
            status: target.status.clone(),
        }],
        components: Vec::new(),
        firmware_class: false,
        downloaded: true,
        eula_accepted: true,
        eula_text: None,
        max_download_bytes: None,
        reboot_behavior: None,
    };
    Ok(DriverPlan {
        schema_version: DRIVER_PLAN_SCHEMA_VERSION,
        plan_id: driver_plan_id(),
        target_build: system.full_build(),
        target_user_sid: system.user_sid.clone(),
        items: vec![DriverPlanItem {
            order: 0,
            source: DriverSource::Manual,
            candidate,
            targets: vec![(*target).clone()],
            manual_package: Some(package),
        }],
    })
}

pub fn validate_driver_plan(
    plan: &DriverPlan,
    system: &SystemInfo,
    inventory: &[HardwareDevice],
    search: &WuaSearchResult,
) -> Result<(), String> {
    if plan.schema_version != DRIVER_PLAN_SCHEMA_VERSION {
        return Err("unsupported driver plan schema".to_string());
    }
    if plan.items.is_empty() || plan.plan_id.trim().is_empty() {
        return Err("driver plan is empty or has no ID".to_string());
    }
    if plan.target_build != system.full_build() || plan.target_user_sid != system.user_sid {
        return Err("driver plan target build or user changed".to_string());
    }
    if plan
        .items
        .iter()
        .enumerate()
        .any(|(index, item)| item.order != index as u32)
    {
        return Err("driver plan order is invalid".to_string());
    }
    let has_wua = plan.items.iter().any(|item| item.source == DriverSource::WindowsUpdate);
    if has_wua {
        validate_wua_search(search)?;
    }
    let mut used_devices = HashSet::new();
    for (index, item) in plan.items.iter().enumerate() {
        if item.order != index as u32 || item.targets.is_empty() {
            return Err("driver plan order or target set is invalid".into());
        }
        match &item.source {
            DriverSource::WindowsUpdate => {
                if item.manual_package.is_some() {
                    return Err("Windows Update plan unexpectedly contains a manual package".into());
                }
                let rebuilt = build_driver_plan(
                    system,
                    inventory,
                    search,
                    std::slice::from_ref(&item.candidate.identity),
                )?;
                let current = &rebuilt.items[0];
                if item.candidate != current.candidate || item.targets != current.targets {
                    return Err("driver plan metadata or device state changed".into());
                }
            }
            DriverSource::Manual => {
                let package = item
                    .manual_package
                    .as_ref()
                    .ok_or_else(|| "manual driver plan has no package descriptor".to_string())?;
                if package.path.trim().is_empty()
                    || package.expected_publisher.trim().is_empty()
                    || !is_sha256(&package.sha256)
                    || !item.candidate.identity.update_id.eq_ignore_ascii_case(&format!(
                        "manual:{}",
                        package.sha256
                    ))
                    || item.candidate.identity.revision != 1
                    || path_indicates_firmware(&package.path)
                    || update_contains_firmware(&item.candidate)
                {
                    return Err("manual driver package identity or metadata changed".into());
                }
                if item.targets.len() != 1
                    || item.candidate.devices.len() != 1
                    || item.candidate.devices[0].instance_id
                        != item.targets[0].instance_id
                    || item.candidate.devices[0].provider != package.expected_publisher
                {
                    return Err("manual driver plan must bind one package to one device".into());
                }
                let current = inventory
                    .iter()
                    .find(|device| {
                        device
                            .instance_id
                            .eq_ignore_ascii_case(&item.targets[0].instance_id)
                    })
                    .ok_or_else(|| "manual driver target disappeared".to_string())?;
                if current != &item.targets[0] || device_is_firmware(current) {
                    return Err("manual driver target state changed or is Firmware".into());
                }
            }
            DriverSource::Vendor { .. } => {
                return Err("vendor direct packages are not enabled in this build".into());
            }
        }
        for target in &item.targets {
            if !used_devices.insert(target.instance_id.to_ascii_uppercase()) {
                return Err(format!("multiple selected packages target {}", target.instance_id));
            }
        }
    }
    Ok(())
}

pub fn match_update_device(candidate: &DriverDevice, inventory: &[HardwareDevice]) -> DeviceMatch {
    let instance_id = candidate.instance_id.trim();
    if !instance_id.is_empty() {
        let exact: Vec<_> = inventory
            .iter()
            .filter(|device| device.instance_id.eq_ignore_ascii_case(instance_id))
            .map(|device| device.instance_id.clone())
            .collect();
        if exact.len() == 1 {
            return DeviceMatch::ExactInstance(exact[0].clone());
        }
        if exact.len() > 1 {
            return DeviceMatch::Ambiguous(exact);
        }
    }

    let candidate_ids: HashSet<_> = candidate
        .hardware_ids
        .iter()
        .map(|id| id.trim().to_ascii_uppercase())
        .filter(|id| !id.is_empty())
        .collect();
    if candidate_ids.is_empty() {
        return DeviceMatch::NoMatch;
    }
    let mut matched: HashMap<String, ()> = HashMap::new();
    for device in inventory {
        if device.instance_id.trim().is_empty() {
            continue;
        }
        if device
            .hardware_ids
            .iter()
            .chain(device.compatible_ids.iter())
            .map(|id| id.trim().to_ascii_uppercase())
            .any(|id| candidate_ids.contains(&id))
        {
            matched.insert(device.instance_id.clone(), ());
        }
    }
    let mut instance_ids: Vec<_> = matched.into_keys().collect();
    instance_ids.sort();
    match instance_ids.as_slice() {
        [id] => DeviceMatch::HardwareIds(id.clone()),
        [] => DeviceMatch::NoMatch,
        _ => DeviceMatch::Ambiguous(instance_ids),
    }
}

pub fn device_is_firmware(device: &HardwareDevice) -> bool {
    device.class.eq_ignore_ascii_case("firmware")
        || device
            .hardware_ids
            .iter()
            .chain(device.compatible_ids.iter())
            .map(|id| id.trim().to_ascii_uppercase())
            .any(|id| id.starts_with("UEFI\\RES_") || id.starts_with("ACPI\\MSFT0200"))
}

pub fn device_is_problematic(device: &HardwareDevice) -> bool {
    device.problem_code.is_some_and(|code| code != 0)
        || device
            .status
            .as_deref()
            .is_some_and(|status| !status.eq_ignore_ascii_case("OK"))
}

pub fn device_uses_generic_microsoft_driver(device: &HardwareDevice) -> bool {
    device
        .installed_driver
        .as_ref()
        .is_some_and(|driver| driver.provider.trim().eq_ignore_ascii_case("Microsoft"))
}

pub fn reboot_behavior_label(value: Option<&str>) -> &'static str {
    match value {
        Some("never") => "не нужна",
        Some("required") => "нужна",
        Some("may_request") => "может потребоваться",
        Some("user_input") => "возможен запрос пользователя",
        _ => "неизвестно",
    }
}

pub fn validate_wua_search(result: &WuaSearchResult) -> Result<(), String> {
    if result.result_code != 2 {
        return Err(format!(
            "Windows Update search did not complete successfully (result {})",
            result.result_code
        ));
    }
    if !result.warnings.is_empty() {
        return Err(format!(
            "Windows Update search returned {} warning(s)",
            result.warnings.len()
        ));
    }
    Ok(())
}

fn title_indicates_firmware(value: &str) -> bool {
    let value = value.to_lowercase();
    ["firmware", "bios", "uefi", "прошив"].iter().any(|marker| value.contains(marker))
}

fn path_indicates_firmware(path: &str) -> bool {
    let filename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    title_indicates_firmware(filename)
}

pub fn update_contains_firmware(update: &DriverUpdate) -> bool {
    update.firmware_class
        || title_indicates_firmware(&update.title)
        || update.devices.iter().any(|device| {
            device.class.eq_ignore_ascii_case("firmware")
                || device.hardware_ids.iter().any(|id| {
                    let id = id.trim().to_ascii_uppercase();
                    id.starts_with("UEFI\\RES_") || id.starts_with("ACPI\\MSFT0200")
                })
        })
        || update.components.iter().any(update_contains_firmware)
}

pub fn validate_cache_exports(
    expected: &UpdateIdentity,
    first: &[CacheManifestEntry],
    second: &[CacheManifestEntry],
) -> Result<(), String> {
    if first.is_empty() || second.is_empty() {
        return Err("cached update export is empty".to_string());
    }
    for (name, manifest) in [("first", first), ("second", second)] {
        let mut paths = HashSet::new();
        for file in manifest {
            if &file.identity != expected {
                return Err(format!(
                    "{name} export contains a different update revision"
                ));
            }
            if file.relative_path.trim().is_empty() || !paths.insert(&file.relative_path) {
                return Err(format!("{name} export has an empty or duplicate file path"));
            }
            if file.bytes == 0 || !is_sha256(&file.sha256) {
                return Err(format!("{name} export has invalid file size or SHA-256"));
            }
            if !file.catalog_verified {
                return Err(format!(
                    "{name} export contains a file not verified against its catalog"
                ));
            }
        }
    }
    let to_key = |files: &[CacheManifestEntry]| {
        let mut keys: Vec<_> = files
            .iter()
            .map(|file| {
                (
                    file.identity.update_id.clone(),
                    file.identity.revision,
                    file.relative_path.clone(),
                    file.bytes,
                    file.sha256.to_ascii_uppercase(),
                )
            })
            .collect();
        keys.sort();
        keys
    };
    if to_key(first) != to_key(second) {
        return Err("cached update exports differ".to_string());
    }
    Ok(())
}

pub fn validate_new_restore_point(
    previous_sequences: &[u32],
    current: &[RestorePoint],
    expected_description: &str,
) -> Result<u32, String> {
    let matches: Vec<_> = current
        .iter()
        .filter(|point| {
            point.sequence > 0
                && !previous_sequences.contains(&point.sequence)
                && point.description == expected_description
        })
        .collect();
    match matches.as_slice() {
        [point] => Ok(point.sequence),
        [] => Err("no new restore point for this run was observed".to_string()),
        _ => Err("more than one new restore point matched this run".to_string()),
    }
}

pub fn validate_installer_signature(
    signature_valid: bool,
    actual_publisher: Option<&str>,
    expected_publisher: &str,
) -> Result<(), String> {
    if !signature_valid {
        return Err("installer signature is missing or invalid".to_string());
    }
    let Some(actual) = actual_publisher else {
        return Err("installer signature has no publisher".to_string());
    };
    if !actual
        .trim()
        .eq_ignore_ascii_case(expected_publisher.trim())
    {
        return Err("installer publisher does not match the expected vendor".to_string());
    }
    Ok(())
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::InstalledDriver;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn identity(revision: u32) -> UpdateIdentity {
        UpdateIdentity {
            update_id: "8f70f430-1d89-4fd0-bbef-630d6a80ed05".to_string(),
            revision,
        }
    }

    fn file(revision: u32, path: &str, hash: &str) -> CacheManifestEntry {
        CacheManifestEntry {
            identity: identity(revision),
            relative_path: path.to_string(),
            bytes: 42,
            sha256: hash.to_string(),
            catalog_verified: true,
            publisher: Some("Microsoft Windows Hardware Compatibility Publisher".to_string()),
        }
    }

    fn hardware_device(instance_id: &str, hardware_id: &str) -> HardwareDevice {
        HardwareDevice {
            instance_id: instance_id.to_string(),
            name: "Display Adapter".to_string(),
            class: "Display".to_string(),
            manufacturer: "Board Vendor".to_string(),
            hardware_ids: vec![hardware_id.to_string()],
            compatible_ids: Vec::new(),
            status: Some("OK".to_string()),
            problem_code: Some(0),
            installed_driver: Some(InstalledDriver {
                provider: "Microsoft".to_string(),
                version: "1.0".to_string(),
                date: "2026-01-01".to_string(),
                inf_name: "display.inf".to_string(),
                manufacturer: "Board Vendor".to_string(),
            }),
        }
    }

    fn system_info() -> SystemInfo {
        SystemInfo {
            os_name: "Windows 11".into(),
            edition_id: "Professional".into(),
            display_version: "26H2".into(),
            architecture: "x64".into(),
            build: 26300,
            ubr: 10251,
            user_sid: "S-1-5-21-1".into(),
            is_elevated: false,
        }
    }

    fn driver_update(revision: u32, title: &str, instance_id: &str) -> DriverUpdate {
        DriverUpdate {
            identity: identity(revision),
            title: title.into(),
            devices: vec![DriverDevice {
                instance_id: instance_id.into(),
                hardware_ids: vec!["PCI\\VEN_1002&DEV_1234".into()],
                class: "Display".into(),
                model: "GPU".into(),
                provider: "Vendor".into(),
                version: format!("2.{revision}"),
                date: "2026-01-01".into(),
                inf_name: "oem42.inf".into(),
                problem_code: None,
                status: None,
            }],
            components: Vec::new(),
            firmware_class: false,
            downloaded: false,
            eula_accepted: false,
            eula_text: None,
            max_download_bytes: Some(1024),
            reboot_behavior: Some("1".into()),
        }
    }

    fn search_with(updates: Vec<DriverUpdate>) -> WuaSearchResult {
        WuaSearchResult {
            result_code: 2,
            warnings: Vec::new(),
            updates,
        }
    }

    #[test]
    fn wua_search_requires_complete_success_without_warnings() {
        let result = WuaSearchResult {
            result_code: 2,
            warnings: Vec::new(),
            updates: Vec::new(),
        };
        assert!(validate_wua_search(&result).is_ok());
        assert!(validate_wua_search(&WuaSearchResult {
            result_code: 3,
            ..result.clone()
        })
        .is_err());
        assert!(validate_wua_search(&WuaSearchResult {
            warnings: vec!["partial search".into()],
            ..result
        })
        .is_err());
    }

    #[test]
    fn firmware_is_detected_in_nested_update_components() {
        let update = DriverUpdate {
            identity: identity(1),
            title: "Optional device bundle".into(),
            devices: Vec::new(),
            components: vec![DriverUpdate {
                identity: identity(2),
                title: "System Firmware".into(),
                devices: vec![DriverDevice {
                    instance_id: "UEFI\\RES_1234".into(),
                    hardware_ids: vec!["UEFI\\RES_1234".into()],
                    class: "System".into(),
                    model: "Firmware".into(),
                    provider: "Microsoft".into(),
                    version: "1".into(),
                    date: String::new(),
                    inf_name: String::new(),
                    problem_code: None,
                    status: None,
                }],
                components: Vec::new(),
                firmware_class: false,
                downloaded: false,
                eula_accepted: false,
                eula_text: None,
                max_download_bytes: None,
                reboot_behavior: None,
            }],
            firmware_class: false,
            downloaded: false,
            eula_accepted: false,
            eula_text: None,
            max_download_bytes: None,
            reboot_behavior: None,
        };
        assert!(update_contains_firmware(&update));
    }

    #[test]
    fn cache_export_requires_same_revision_files_and_catalog_evidence() {
        let first = vec![file(4, "driver.cat", &"a".repeat(64))];
        let second = vec![file(4, "driver.cat", &"A".repeat(64))];
        assert!(validate_cache_exports(&identity(4), &first, &second).is_ok());
        assert!(validate_cache_exports(&identity(5), &first, &second).is_err());
        assert!(validate_cache_exports(
            &identity(4),
            &first,
            &[file(4, "driver.cat", &"b".repeat(64))]
        )
        .is_err());
        let mut unverified = second;
        unverified[0].catalog_verified = false;
        assert!(validate_cache_exports(&identity(4), &first, &unverified).is_err());
    }

    #[test]
    fn restore_point_must_be_new_and_unique_for_this_run() {
        assert_eq!(
            validate_new_restore_point(
                &[3],
                &[
                    RestorePoint {
                        sequence: 3,
                        description: "previous".into(),
                    },
                    RestorePoint {
                        sequence: 4,
                        description: "wi-9-run".into(),
                    },
                ],
                "wi-9-run"
            )
            .unwrap(),
            4
        );
        assert!(validate_new_restore_point(
            &[4],
            &[RestorePoint {
                sequence: 4,
                description: "wi-9-run".into(),
            }],
            "wi-9-run"
        )
        .is_err());
    }

    #[test]
    fn installer_requires_valid_signature_and_expected_publisher() {
        assert!(validate_installer_signature(true, Some("AMD Inc."), "amd inc.").is_ok());
        assert!(validate_installer_signature(false, Some("AMD Inc."), "AMD Inc.").is_err());
        assert!(validate_installer_signature(true, Some("Unknown"), "AMD Inc.").is_err());
        assert!(validate_installer_signature(true, None, "AMD Inc.").is_err());
    }

    #[test]
    fn reboot_behavior_is_reported_without_guessing() {
        assert_eq!(reboot_behavior_label(Some("required")), "нужна");
        assert_eq!(
            reboot_behavior_label(Some("may_request")),
            "может потребоваться"
        );
        assert_eq!(
            reboot_behavior_label(Some("user_input")),
            "возможен запрос пользователя"
        );
        assert_eq!(reboot_behavior_label(None), "неизвестно");
    }

    #[test]
    fn device_matching_prefers_instance_id_and_blocks_ambiguous_hardware_ids() {
        let inventory = vec![
            hardware_device("PCI\\VEN_1002&DEV_1234\\A", "PCI\\VEN_1002&DEV_1234"),
            hardware_device("PCI\\VEN_1002&DEV_1234\\B", "PCI\\VEN_1002&DEV_1234"),
        ];
        let candidate = DriverDevice {
            instance_id: "pci\\ven_1002&dev_1234\\b".into(),
            hardware_ids: vec!["PCI\\VEN_1002&DEV_1234".into()],
            class: "Display".into(),
            model: "GPU".into(),
            provider: "AMD".into(),
            version: "2.0".into(),
            date: "2026-01-01".into(),
            inf_name: "oem42.inf".into(),
            problem_code: None,
            status: None,
        };
        assert_eq!(
            match_update_device(&candidate, &inventory),
            DeviceMatch::ExactInstance("PCI\\VEN_1002&DEV_1234\\B".into())
        );
        let without_instance = DriverDevice {
            instance_id: String::new(),
            ..candidate
        };
        assert_eq!(
            match_update_device(&without_instance, &inventory),
            DeviceMatch::Ambiguous(vec![
                "PCI\\VEN_1002&DEV_1234\\A".into(),
                "PCI\\VEN_1002&DEV_1234\\B".into()
            ])
        );
    }

    #[test]
    fn device_matching_accepts_one_compatible_id_match() {
        let mut device = hardware_device("PCI\\TEST\\0", "PCI\\VEN_1002&DEV_1234");
        device.compatible_ids = vec!["PCI\\CC_0300".into()];
        let candidate = DriverDevice {
            instance_id: String::new(),
            hardware_ids: vec!["pci\\cc_0300".into()],
            class: "Display".into(),
            model: "GPU".into(),
            provider: "Vendor".into(),
            version: "2.0".into(),
            date: String::new(),
            inf_name: String::new(),
            problem_code: None,
            status: None,
        };
        assert_eq!(
            match_update_device(&candidate, &[device]),
            DeviceMatch::HardwareIds("PCI\\TEST\\0".into())
        );
    }

    #[test]
    fn driver_plan_binds_order_identity_build_sid_and_device_state() {
        let system = system_info();
        let inventory = vec![hardware_device(
            "PCI\\VEN_1002&DEV_1234\\A",
            "PCI\\VEN_1002&DEV_1234",
        )];
        let search = search_with(vec![driver_update(
            1,
            "Display driver",
            "PCI\\VEN_1002&DEV_1234\\A",
        )]);
        let plan = build_driver_plan(&system, &inventory, &search, &[identity(1)]).unwrap();
        assert_eq!(plan.items[0].order, 0);
        assert_eq!(plan.target_build, "26300.10251");
        assert!(validate_driver_plan(&plan, &system, &inventory, &search).is_ok());

        let mut changed_device = inventory.clone();
        changed_device[0].status = Some("Error".into());
        assert!(validate_driver_plan(&plan, &system, &changed_device, &search).is_err());
        let mut changed_system = system.clone();
        changed_system.user_sid = "S-1-5-21-2".into();
        assert!(validate_driver_plan(&plan, &changed_system, &inventory, &search).is_err());
        assert!(
            validate_driver_plan(&plan, &system, &inventory, &search_with(Vec::new())).is_err()
        );
    }

    #[test]
    fn driver_plan_blocks_firmware_duplicates_and_competing_updates() {
        let system = system_info();
        let inventory = vec![hardware_device(
            "PCI\\VEN_1002&DEV_1234\\A",
            "PCI\\VEN_1002&DEV_1234",
        )];
        let mut firmware = driver_update(1, "Display driver", "PCI\\VEN_1002&DEV_1234\\A");
        firmware.components.push(DriverUpdate {
            identity: identity(2),
            title: "Firmware component".into(),
            devices: Vec::new(),
            components: Vec::new(),
            firmware_class: true,
            downloaded: false,
            eula_accepted: false,
            eula_text: None,
            max_download_bytes: None,
            reboot_behavior: None,
        });
        assert!(build_driver_plan(
            &system,
            &inventory,
            &search_with(vec![firmware]),
            &[identity(1)]
        )
        .unwrap_err()
        .contains("Firmware"));

        let two = search_with(vec![
            driver_update(1, "Display driver", "PCI\\VEN_1002&DEV_1234\\A"),
            driver_update(2, "Alternate display driver", "PCI\\VEN_1002&DEV_1234\\A"),
        ]);
        assert!(build_driver_plan(&system, &inventory, &two, &[identity(1), identity(2)]).is_err());
        assert!(build_driver_plan(&system, &inventory, &two, &[identity(1), identity(1)]).is_err());
    }

    #[test]
    fn firmware_labels_are_rejected_even_without_firmware_class() {
        let update = driver_update(1, "System UEFI update", "PCI\\GPU\\A");
        assert!(update_contains_firmware(&update));
        assert!(!update_contains_firmware(&driver_update(1, "Display driver", "PCI\\GPU\\A")));

        let (_, context) = two_target_plan();
        let package = DriverPackageDescriptor {
            path: r"C:\Drivers\Intel_BIOS_Update.exe".into(),
            expected_publisher: "Intel Corporation".into(),
            sha256: "A".repeat(64),
            args: vec![],
        };
        assert!(build_manual_driver_plan(
            &context.system, &context.inventory, "PCI\\GPU\\A", package.clone()
        ).is_err());

        let mut safe = package;
        safe.path = r"C:\BIOS archive\display.exe".into();
        let mut plan = build_manual_driver_plan(
            &context.system, &context.inventory, "PCI\\GPU\\A", safe
        ).unwrap();
        assert!(validate_driver_plan(&plan, &context.system, &context.inventory, &context.search).is_ok());
        plan.items[0].manual_package.as_mut().unwrap().path =
            r"C:\Drivers\firmware.exe".into();
        assert!(validate_driver_plan(&plan, &context.system, &context.inventory, &context.search).is_err());
    }

    #[test]
    fn manual_driver_plan_binds_signed_file_identity_and_one_pnp_target() {
        let (_, context) = two_target_plan();
        let package = DriverPackageDescriptor {
            path: "C:\\Drivers\\vendor.exe".into(),
            expected_publisher: "NVIDIA Corporation".into(),
            sha256: "A".repeat(64),
            args: vec!["/s".into(), "/noreboot".into()],
        };
        let plan = build_manual_driver_plan(
            &context.system,
            &context.inventory,
            "PCI\\GPU\\A",
            package,
        )
        .unwrap();
        assert_eq!(plan.items[0].source, DriverSource::Manual);
        assert_eq!(plan.items[0].targets[0].instance_id, "PCI\\GPU\\A");
        assert!(validate_driver_plan(&plan, &context.system, &context.inventory, &context.search).is_ok());

        let mut stale = context.inventory.clone();
        stale[0].status = Some("Error".into());
        assert!(validate_driver_plan(&plan, &context.system, &stale, &context.search).is_err());
        let mut malformed = plan.clone();
        malformed.items[0].manual_package.as_mut().unwrap().sha256 = "bad".into();
        assert!(validate_driver_plan(&malformed, &context.system, &context.inventory, &context.search).is_err());
    }

    #[test]
    fn mixed_wua_and_manual_packages_share_one_confirmation_restore_and_log() {
        let (_, context) = two_target_plan();
        let mut plan = build_driver_plan(
            &context.system,
            &context.inventory,
            &context.search,
            &[identity(1)],
        )
        .unwrap();
        let manual = build_manual_driver_plan(
            &context.system,
            &context.inventory,
            "PCI\\GPU\\B",
            DriverPackageDescriptor {
                path: "C:\\Drivers\\vendor.exe".into(),
                expected_publisher: "NVIDIA Corporation".into(),
                sha256: "b".repeat(64),
                args: vec!["/s".into(), "/noreboot".into()],
            },
        )
        .unwrap();
        let mut manual_item = manual.items.into_iter().next().unwrap();
        manual_item.order = 1;
        plan.items.push(manual_item);
        assert!(validate_driver_plan(&plan, &context.system, &context.inventory, &context.search).is_ok());
        let backend = MockQueueBackend {
            context: RefCell::new(context),
            outcomes: RefCell::new(Vec::new()),
            install_calls: RefCell::new(0),
            restore_calls: RefCell::new(0),
            source_error: false,
            restore_error: false,
        };
        let storage = mock_queue_storage(None);
        let (log, _) = apply_driver_plan(&backend, &storage, &plan, true).unwrap();
        assert_eq!(*backend.restore_calls.borrow(), 1);
        assert_eq!(*backend.install_calls.borrow(), 2);
        assert_eq!(log.operations[1].source, DriverSource::Manual);
        assert_eq!(log.operations[1].target_instance_ids, ["PCI\\GPU\\B"]);
    }

    struct MockQueueBackend {
        context: RefCell<DriverExecutionContext>,
        outcomes: RefCell<Vec<Result<DriverInstallOutcome, String>>>,
        install_calls: RefCell<usize>,
        restore_calls: RefCell<usize>,
        source_error: bool,
        restore_error: bool,
    }

    impl DriverQueueBackend for MockQueueBackend {
        fn current_context(&self, _needs_wua: bool) -> Result<DriverExecutionContext, String> {
            Ok(self.context.borrow().clone())
        }

        fn verify_source(&self, _item: &DriverPlanItem) -> Result<(), String> {
            if self.source_error { Err("untrusted source".into()) } else { Ok(()) }
        }

        fn create_restore_point(&self, description: &str) -> Result<RestorePointEvidence, String> {
            *self.restore_calls.borrow_mut() += 1;
            if self.restore_error { return Err("System Restore is disabled".into()); }
            Ok(RestorePointEvidence { sequence: 42, description: description.into() })
        }

        fn install(&self, _item: &DriverPlanItem) -> Result<DriverInstallOutcome, String> {
            *self.install_calls.borrow_mut() += 1;
            let mut outcomes = self.outcomes.borrow_mut();
            if outcomes.is_empty() {
                return Ok(DriverInstallOutcome {
                    succeeded: true,
                    target_driver_version: None,
                    file_sha256: vec!["a".repeat(64)],
                    hresult: Some(0),
                    reboot_required: false,
                    reason: None,
                    after: Vec::new(),
                });
            }
            outcomes.remove(0)
        }
    }

    struct MockQueueStorage {
        locked: Rc<RefCell<bool>>,
        fail_log_save_at: Option<usize>,
        log_save_calls: RefCell<usize>,
        saved_plans: RefCell<Vec<DriverPlan>>,
        saved_logs: RefCell<Vec<DriverLog>>,
    }

    struct MockDriverLock(Rc<RefCell<bool>>);

    impl Drop for MockDriverLock {
        fn drop(&mut self) {
            *self.0.borrow_mut() = false;
        }
    }

    impl DriverQueueStorage for MockQueueStorage {
        fn acquire_driver_lock(&self) -> Result<Box<dyn std::any::Any>, String> {
            if *self.locked.borrow() {
                return Err("another operation is already active".to_string());
            }
            *self.locked.borrow_mut() = true;
            Ok(Box::new(MockDriverLock(self.locked.clone())))
        }

        fn save_driver_plan(&self, plan: &DriverPlan) -> Result<(), String> {
            self.saved_plans.borrow_mut().push(plan.clone());
            Ok(())
        }

        fn save_driver_log(&self, log: &DriverLog) -> Result<(), String> {
            let mut calls = self.log_save_calls.borrow_mut();
            *calls += 1;
            if self.fail_log_save_at == Some(*calls) {
                return Err("simulated driver log write failure".to_string());
            }
            self.saved_logs.borrow_mut().push(log.clone());
            Ok(())
        }
    }

    fn two_target_plan() -> (DriverPlan, DriverExecutionContext) {
        let mut system = system_info();
        system.is_elevated = true;
        let first = hardware_device("PCI\\GPU\\A", "PCI\\VEN_1002&DEV_1234");
        let second = hardware_device("PCI\\GPU\\B", "PCI\\VEN_1002&DEV_1234");
        let search = search_with(vec![
            driver_update(1, "First display driver", "PCI\\GPU\\A"),
            driver_update(2, "Second display driver", "PCI\\GPU\\B"),
        ]);
        let inventory = vec![first, second];
        let selected = vec![identity(1), identity(2)];
        let plan = build_driver_plan(&system, &inventory, &search, &selected).unwrap();
        (
            plan,
            DriverExecutionContext {
                system,
                inventory,
                search,
            },
        )
    }

    fn mock_queue_storage(fail_log_save_at: Option<usize>) -> MockQueueStorage {
        MockQueueStorage {
            locked: Rc::new(RefCell::new(false)),
            fail_log_save_at,
            log_save_calls: RefCell::new(0),
            saved_plans: RefCell::new(Vec::new()),
            saved_logs: RefCell::new(Vec::new()),
        }
    }

    fn mock_install_outcome(succeeded: bool, reboot_required: bool) -> DriverInstallOutcome {
        DriverInstallOutcome {
            succeeded,
            target_driver_version: None,
            file_sha256: vec!["a".repeat(64)],
            hresult: Some(if succeeded { 0 } else { -1 }),
            reboot_required,
            reason: (!succeeded).then(|| "simulated install failure".to_string()),
            after: Vec::new(),
        }
    }

    #[test]
    fn driver_queue_requires_confirmation_and_revalidates_before_changes() {
        let (plan, context) = two_target_plan();
        let backend = MockQueueBackend {
            context: RefCell::new(context.clone()),
            outcomes: RefCell::new(Vec::new()),
            install_calls: RefCell::new(0),
            restore_calls: RefCell::new(0),
            source_error: false,
            restore_error: false,
        };
        let storage = mock_queue_storage(None);
        assert!(apply_driver_plan(&backend, &storage, &plan, false).is_err());
        assert_eq!(*backend.install_calls.borrow(), 0);
        assert!(storage.saved_plans.borrow().is_empty());

        let mut stale_context = context;
        stale_context.system.ubr += 1;
        *backend.context.borrow_mut() = stale_context;
        assert!(apply_driver_plan(&backend, &storage, &plan, true).is_err());
        assert_eq!(*backend.install_calls.borrow(), 0);
        assert!(storage.saved_plans.borrow().is_empty());
    }

    #[test]
    fn driver_queue_logs_failure_and_continues_independent_updates() {
        let (plan, context) = two_target_plan();
        let backend = MockQueueBackend {
            context: RefCell::new(context),
            outcomes: RefCell::new(vec![
                Ok(mock_install_outcome(false, false)),
                Ok(mock_install_outcome(true, true)),
            ]),
            install_calls: RefCell::new(0),
            restore_calls: RefCell::new(0),
            source_error: false,
            restore_error: false,
        };
        let storage = mock_queue_storage(None);
        let (log, reboot) = apply_driver_plan(&backend, &storage, &plan, true).unwrap();
        assert_eq!(*backend.install_calls.borrow(), 2);
        assert_eq!(log.operations[0].status, DriverOperationStatus::Failed);
        assert_eq!(log.operations[1].status, DriverOperationStatus::Succeeded);
        assert!(reboot);
        assert!(log.finished_at_unix.is_some());
        assert_eq!(storage.saved_logs.borrow().last(), Some(&log));
        assert!(!*storage.locked.borrow());
    }

    #[test]
    fn driver_queue_stops_after_journal_failure() {
        let (plan, context) = two_target_plan();
        let backend = MockQueueBackend {
            context: RefCell::new(context),
            outcomes: RefCell::new(Vec::new()),
            install_calls: RefCell::new(0),
            restore_calls: RefCell::new(0),
            source_error: false,
            restore_error: false,
        };
        for (failure_at, expected_installs) in [(3, 0), (4, 1), (5, 1)] {
            *backend.install_calls.borrow_mut() = 0;
            let storage = mock_queue_storage(Some(failure_at));
            assert!(apply_driver_plan(&backend, &storage, &plan, true).is_err());
            assert_eq!(*backend.install_calls.borrow(), expected_installs);
            assert!(!*storage.locked.borrow());
            if failure_at == 4 {
                let logs = storage.saved_logs.borrow();
                let last = logs.last().unwrap();
                assert_eq!(last.operations[0].status, DriverOperationStatus::InProgress);
                assert_eq!(last.operations[1].status, DriverOperationStatus::Pending);
            }
        }
    }

    #[test]
    fn driver_queue_blocks_without_admin_or_verified_restore_point() {
        let (plan, mut context) = two_target_plan();
        let backend = MockQueueBackend {
            context: RefCell::new(context.clone()),
            outcomes: RefCell::new(Vec::new()),
            install_calls: RefCell::new(0),
            restore_calls: RefCell::new(0),
            source_error: false,
            restore_error: true,
        };
        let storage = mock_queue_storage(None);
        context.system.is_elevated = false;
        *backend.context.borrow_mut() = context;
        assert!(apply_driver_plan(&backend, &storage, &plan, true)
            .unwrap_err()
            .contains("administrator"));
        assert_eq!(*backend.restore_calls.borrow(), 0);
        assert_eq!(*backend.install_calls.borrow(), 0);

        *backend.context.borrow_mut() = two_target_plan().1;
        assert!(apply_driver_plan(&backend, &storage, &plan, true)
            .unwrap_err()
            .contains("restore point"));
        assert_eq!(*backend.restore_calls.borrow(), 1);
        assert_eq!(*backend.install_calls.borrow(), 0);
        let last_log = storage.saved_logs.borrow().last().unwrap().clone();
        assert!(last_log.operations.iter().all(|op| {
            op.status == DriverOperationStatus::Skipped
                && op.reason.as_deref().unwrap_or_default().contains("restore point")
        }));
    }

    #[test]
    fn driver_queue_skips_untrusted_source_and_runs_only_verified_items() {
        let (plan, context) = two_target_plan();
        let backend = MockQueueBackend {
            context: RefCell::new(context),
            outcomes: RefCell::new(Vec::new()),
            install_calls: RefCell::new(0),
            restore_calls: RefCell::new(0),
            source_error: true,
            restore_error: false,
        };
        let storage = mock_queue_storage(None);
        let (log, _) = apply_driver_plan(&backend, &storage, &plan, true).unwrap();
        assert_eq!(*backend.install_calls.borrow(), 0);
        assert_eq!(*backend.restore_calls.borrow(), 0);
        assert!(log.operations.iter().all(|op| op.status == DriverOperationStatus::Skipped));
        assert!(log.operations[0].reason.as_deref().unwrap().contains("source verification failed"));
    }

    #[test]
    fn driver_queue_reports_ordered_progress_to_the_ui() {
        let (plan, context) = two_target_plan();
        let backend = MockQueueBackend {
            context: RefCell::new(context),
            outcomes: RefCell::new(Vec::new()),
            install_calls: RefCell::new(0),
            restore_calls: RefCell::new(0),
            source_error: false,
            restore_error: false,
        };
        let storage = mock_queue_storage(None);
        let mut progress = Vec::new();
        apply_driver_plan_with_progress(&backend, &storage, &plan, true, |stage| progress.push(stage))
            .unwrap();
        assert!(matches!(progress[0], DriverQueueProgress::ValidatingPlan));
        assert!(matches!(progress[1], DriverQueueProgress::VerifyingSources));
        assert!(matches!(progress[2], DriverQueueProgress::CreatingRestorePoint));
        assert!(progress.iter().any(|stage| matches!(stage, DriverQueueProgress::Installing { order: 2, total: 2, .. })));
        assert!(matches!(progress.last(), Some(DriverQueueProgress::Completed)));
    }

    #[test]
    fn device_states_distinguish_problem_codes_status_and_generic_driver() {
        let mut device = hardware_device("PCI\\TEST\\0", "PCI\\VEN_1002&DEV_1234");
        assert!(device_uses_generic_microsoft_driver(&device));
        assert!(!device_is_problematic(&device));
        device.problem_code = Some(28);
        assert!(device_is_problematic(&device));
        device.problem_code = Some(0);
        device.status = Some("Error".into());
        assert!(device_is_problematic(&device));
    }
}
