use serde::{Deserialize, Serialize};

pub const CATALOG_SCHEMA_VERSION: u32 = 1;
pub const SCAN_SCHEMA_VERSION: u32 = 1;
pub const PLAN_SCHEMA_VERSION: u32 = 1;
pub const RUN_LOG_SCHEMA_VERSION: u32 = 1;
pub const HARDWARE_SCHEMA_VERSION: u32 = 1;

/// Action category aligned with docs/v1-contract.md.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionCategory {
    Cleanup,
    Privacy,
    AppRemoval,
    Installer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionScope {
    CurrentUser,
    Machine,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reversibility {
    Reversible,
    Irreversible,
    /// Package can be reinstalled, but local data is not restored.
    ReinstallOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub version: u32,
    pub title: String,
    pub category: ActionCategory,
    pub scope: ActionScope,
    pub requires_admin: bool,
    pub impact: String,
    pub reversibility: Reversibility,
    pub handler: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reinstall_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub schema_version: u32,
    pub catalog_version: u32,
    pub actions: Vec<Action>,
}

/// Detected OS and user profile identity. Never relies on registry ProductName.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemInfo {
    pub os_name: String,
    pub edition_id: String,
    pub display_version: String,
    pub architecture: String,
    pub build: u32,
    pub ubr: u32,
    pub user_sid: String,
    pub is_elevated: bool,
}

impl SystemInfo {
    pub fn full_build(&self) -> String {
        format!("{}.{}", self.build, self.ubr)
    }

    pub fn is_supported_v1_target(&self) -> bool {
        self.build >= 26300
            && self.architecture == "x64"
            && self.edition_id.eq_ignore_ascii_case("Professional")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionScan {
    pub action_id: String,
    pub applicable: bool,
    pub current_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanResult {
    pub schema_version: u32,
    pub catalog_version: u32,
    pub system: SystemInfo,
    pub actions: Vec<ActionScan>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub action_id: String,
    pub order: u32,
    pub observed_state: String,
    pub requires_admin: bool,
    pub reversibility: Reversibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default)]
    pub requires_reboot_before: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub schema_version: u32,
    pub catalog_version: u32,
    pub plan_id: String,
    pub target_build: String,
    pub target_user_sid: String,
    pub items: Vec<PlanItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegSnapshot {
    Absent,
    Dword { value: u32 },
}

impl RegSnapshot {
    pub fn describe(&self) -> String {
        match self {
            RegSnapshot::Absent => "default (not set)".to_string(),
            RegSnapshot::Dword { value: 0 } => "disabled (0)".to_string(),
            RegSnapshot::Dword { value: 1 } => "enabled (1)".to_string(),
            RegSnapshot::Dword { value } => format!("dword ({value})"),
        }
    }
}

pub fn is_known_handler(handler: &str) -> bool {
    matches!(
        handler,
        "hklm_allow_telemetry"
            | "hkcu_feedback_frequency"
            | "hkcu_tailored_experiences"
            | "hkcu_advertising_id"
            | "hkcu_tips_suggestions"
            | "hkcu_scoobe_engagement"
            | "hkcu_silent_installed_apps"
            | "hkcu_soft_landing"
            | "hkcu_start_recommendations"
            | "hkcu_settings_content"
            | "hkcu_search_highlights"
            | "hkcu_search_store_suggestions"
            | "hklm_activity_history"
            | "hkcu_app_launch_tracking"
            | "cleanup_delivery_optimization"
            | "cleanup_thumbnails"
            | "cleanup_directx_shaders"
            | "cleanup_user_temp"
            | "cleanup_windows_temp"
            | "cleanup_update_remnants"
            | "cleanup_crash_dumps_logs"
            | "appx_remove_current_user"
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationStatus {
    InProgress,
    Applied,
    Skipped,
    Failed,
    DeferredReboot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationResult {
    pub action_id: String,
    pub status: OperationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub reboot_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_state: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunLog {
    pub schema_version: u32,
    pub plan_id: String,
    pub started_at_unix: u64,
    pub finished_at_unix: Option<u64>,
    pub operations: Vec<OperationResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub name: String,
    pub manufacturer: String,
    pub cores: u32,
    pub threads: u32,
    pub max_clock_mhz: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardInfo {
    pub manufacturer: String,
    pub product: String,
    pub version: String,
    pub bios_vendor: String,
    pub bios_version: String,
    pub bios_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RamStick {
    pub manufacturer: String,
    pub part_number: String,
    pub capacity_bytes: u64,
    pub speed_mhz: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskInfo {
    pub model: String,
    pub bus_type: String,
    pub media_type: String,
    pub size_bytes: u64,
    pub firmware: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemDevice {
    pub name: String,
    pub class: String,
    pub manufacturer: String,
    pub status: String,
    pub problem_code: u32,
    pub instance_id: String,
    pub hardware_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverEntry {
    pub device_class: String,
    pub device_name: String,
    pub manufacturer: String,
    pub provider: String,
    pub version: String,
    pub date: String,
    pub hardware_id: String,
    pub is_generic_microsoft: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledDriver {
    pub provider: String,
    pub version: String,
    pub date: String,
    pub inf_name: String,
    pub manufacturer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareDevice {
    pub instance_id: String,
    pub name: String,
    pub class: String,
    pub manufacturer: String,
    pub hardware_ids: Vec<String>,
    pub compatible_ids: Vec<String>,
    pub status: Option<String>,
    pub problem_code: Option<u32>,
    pub installed_driver: Option<InstalledDriver>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareReport {
    pub schema_version: u32,
    pub board: BoardInfo,
    pub cpus: Vec<CpuInfo>,
    pub ram: Vec<RamStick>,
    pub disks: Vec<DiskInfo>,
    pub problem_devices: Vec<ProblemDevice>,
    pub key_drivers: Vec<DriverEntry>,
    #[serde(default)]
    pub devices: Vec<HardwareDevice>,
    #[serde(default)]
    pub inventory_errors: Vec<String>,
}
