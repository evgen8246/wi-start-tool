use crate::core::{Action, ActionCategory, RegSnapshot, StateBackend, SystemInfo, SystemProbe};

pub mod appx;
pub mod cleanup;
pub mod driver_security;
pub mod hardware;
pub mod installer;
pub mod wua;
pub mod vendor;

pub struct WindowsProbe;

/// Derives OS display name from build number; registry ProductName reports "Windows 10" on Win11.
pub fn os_name_from_build(build: u32) -> &'static str {
    if build >= 22000 {
        "Windows 11"
    } else {
        "Windows 10"
    }
}

/// Returns true if a policy DWORD overrides the setting.
/// `conflict_value == None` means any existing DWORD counts as managed/conflicting.
pub fn policy_value_conflicts(value: u32, conflict_value: Option<u32>) -> bool {
    match conflict_value {
        Some(expected) => value == expected,
        None => true,
    }
}

fn format_app_inspect_result(
    action: &Action,
    result: appx::AppxInspectResult,
) -> (bool, String, Option<String>) {
    match result {
        appx::AppxInspectResult::NotInstalled => (
            false,
            "not installed".to_string(),
            Some("not installed in current user profile".to_string()),
        ),
        appx::AppxInspectResult::Ambiguous(n) => (
            false,
            "ambiguous".to_string(),
            Some(format!("ambiguous package match ({n} packages)")),
        ),
        appx::AppxInspectResult::NonRemovable(full) => (
            false,
            "non-removable".to_string(),
            Some(format!("{full} is marked NonRemovable")),
        ),
        appx::AppxInspectResult::Removable { info, note } => {
            let reinstall = action
                .reinstall_hint
                .as_deref()
                .map(|h| format!("reinstall: {h}"));
            let combined: Vec<String> = [note, reinstall].into_iter().flatten().collect();
            let skip_or_note = if combined.is_empty() {
                None
            } else {
                Some(combined.join("; "))
            };
            (true, format!("installed ({})", info.package_full_name), skip_or_note)
        }
    }
}

#[cfg(windows)]
impl SystemProbe for WindowsProbe {
    fn detect_system(&self) -> Result<SystemInfo, String> {
        let cv = win32::read_current_version()?;
        let (user_sid, is_elevated) = win32::read_current_token_info()?;
        let architecture = win32::read_native_arch();

        Ok(SystemInfo {
            os_name: os_name_from_build(cv.build).to_string(),
            edition_id: cv.edition_id,
            display_version: cv.display_version,
            architecture: architecture.to_string(),
            build: cv.build,
            ubr: cv.ubr,
            user_sid,
            is_elevated,
        })
    }
}

#[cfg(windows)]
impl StateBackend for WindowsProbe {
    fn read_state(&self, action: &Action) -> Result<RegSnapshot, String> {
        if matches!(action.category, ActionCategory::Cleanup | ActionCategory::AppRemoval) {
            return Ok(RegSnapshot::Absent);
        }
        let spec = win32::find_spec(&action.handler)?;
        win32::read_dword_at(spec.hive, spec.subkey, spec.value_name)
    }

    fn apply_action(&self, action: &Action) -> Result<RegSnapshot, String> {
        if action.category == ActionCategory::AppRemoval {
            let pkg = action
                .package_id
                .as_deref()
                .ok_or_else(|| format!("missing package_id for '{}'", action.id))?;
            appx::remove_and_verify(pkg)?;
            return Ok(RegSnapshot::Absent);
        }
        if action.category == ActionCategory::Cleanup {
            if action.handler == "cleanup_update_remnants" {
                cleanup::run_update_remnants_cleanup()?;
            } else {
                let _ = cleanup::run_dir_cleanup(&action.handler)?;
            }
            return Ok(RegSnapshot::Absent);
        }
        let spec = win32::find_spec(&action.handler)?;
        let target = RegSnapshot::Dword {
            value: spec.apply_value,
        };
        win32::write_dword_at(spec.hive, spec.subkey, spec.value_name, &target)?;
        win32::read_dword_at(spec.hive, spec.subkey, spec.value_name)
    }

    fn restore_state(&self, action: &Action, target: &RegSnapshot) -> Result<RegSnapshot, String> {
        if matches!(action.category, ActionCategory::Cleanup | ActionCategory::AppRemoval) {
            return Err("cleanup and app removal cannot be rolled back via registry".to_string());
        }
        let spec = win32::find_spec(&action.handler)?;
        win32::write_dword_at(spec.hive, spec.subkey, spec.value_name, target)?;
        win32::read_dword_at(spec.hive, spec.subkey, spec.value_name)
    }

    fn check_policy_conflict(&self, action: &Action) -> Result<Option<String>, String> {
        if matches!(action.category, ActionCategory::Cleanup | ActionCategory::AppRemoval) {
            return Ok(None);
        }
        let spec = win32::find_spec(&action.handler)?;
        win32::check_policies(spec.policies)
    }

    fn check_cleanup_applicability(&self, action: &Action) -> Result<Option<String>, String> {
        if action.handler == "cleanup_update_remnants" {
            let sys = self.detect_system()?;
            return cleanup::check_update_remnants_applicability(sys.is_elevated);
        }
        Ok(None)
    }

    fn estimate_cleanup_bytes(&self, action: &Action) -> Result<Option<u64>, String> {
        Ok(cleanup::estimate_handler(&action.handler))
    }

    fn volume_free_space(&self, action: &Action) -> Result<Option<(String, u64)>, String> {
        let probe_path = cleanup::targets_for_handler(&action.handler)
            .into_iter()
            .next()
            .map(|t| t.path)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\"));
        Ok(cleanup::volume_free_bytes(&probe_path).ok())
    }

    fn inspect_app_removal(&self, action: &Action) -> Result<(bool, String, Option<String>), String> {
        let pkg = action
            .package_id
            .as_deref()
            .ok_or_else(|| format!("missing package_id for '{}'", action.id))?;
        Ok(format_app_inspect_result(action, appx::inspect_package(pkg)?))
    }

    fn inspect_app_removals(
        &self,
        actions: &[&Action],
    ) -> Result<std::collections::HashMap<String, (bool, String, Option<String>)>, String> {
        let names: Vec<&str> = actions
            .iter()
            .map(|a| {
                a.package_id
                    .as_deref()
                    .ok_or_else(|| format!("missing package_id for '{}'", a.id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut batch = appx::inspect_packages_batch(&names)?;
        let mut out = std::collections::HashMap::with_capacity(actions.len());
        for action in actions {
            let pkg = action.package_id.as_deref().unwrap();
            let res = batch
                .remove(pkg)
                .unwrap_or(appx::AppxInspectResult::NotInstalled);
            out.insert(action.id.clone(), format_app_inspect_result(action, res));
        }
        Ok(out)
    }
}

#[cfg(not(windows))]
impl SystemProbe for WindowsProbe {
    fn detect_system(&self) -> Result<SystemInfo, String> {
        Err("WindowsProbe is only supported on Windows".to_string())
    }
}

#[cfg(not(windows))]
impl StateBackend for WindowsProbe {
    fn read_state(&self, _action: &Action) -> Result<RegSnapshot, String> {
        Err("WindowsProbe is only supported on Windows".to_string())
    }
    fn apply_action(&self, _action: &Action) -> Result<RegSnapshot, String> {
        Err("WindowsProbe is only supported on Windows".to_string())
    }
    fn restore_state(&self, _action: &Action, _target: &RegSnapshot) -> Result<RegSnapshot, String> {
        Err("WindowsProbe is only supported on Windows".to_string())
    }
}

#[cfg(windows)]
mod win32 {
    use crate::core::RegSnapshot;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, LocalFree, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE, HLOCAL,
    };
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TokenUser, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE,
        REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::System::SystemInformation::{
        GetNativeSystemInfo, PROCESSOR_ARCHITECTURE_AMD64, PROCESSOR_ARCHITECTURE_ARM64,
        PROCESSOR_ARCHITECTURE_INTEL, SYSTEM_INFO,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    #[derive(Clone, Copy)]
    pub enum Hive {
        Hkcu,
        Hklm,
    }

    impl Hive {
        fn root(self) -> HKEY {
            match self {
                Hive::Hkcu => HKEY_CURRENT_USER,
                Hive::Hklm => HKEY_LOCAL_MACHINE,
            }
        }
        fn label(self) -> &'static str {
            match self {
                Hive::Hkcu => "HKCU",
                Hive::Hklm => "HKLM",
            }
        }
    }

    pub struct PolicySpec {
        pub hive: Hive,
        pub subkey: &'static str,
        pub value_name: &'static str,
        pub conflict_value: Option<u32>,
    }

    pub struct RegSpec {
        pub handler: &'static str,
        pub hive: Hive,
        pub subkey: &'static str,
        pub value_name: &'static str,
        pub apply_value: u32,
        pub policies: &'static [PolicySpec],
    }

    const POL_TELEMETRY: &[PolicySpec] = &[
        PolicySpec {
            hive: Hive::Hklm,
            subkey: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            value_name: "AllowTelemetry",
            conflict_value: None,
        },
        PolicySpec {
            hive: Hive::Hkcu,
            subkey: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            value_name: "AllowTelemetry",
            conflict_value: None,
        },
    ];
    const POL_FEEDBACK: &[PolicySpec] = &[PolicySpec {
        hive: Hive::Hklm,
        subkey: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
        value_name: "DoNotShowFeedbackNotifications",
        conflict_value: Some(1),
    }];
    const POL_TAILORED: &[PolicySpec] = &[PolicySpec {
        hive: Hive::Hklm,
        subkey: r"SOFTWARE\Policies\Microsoft\Windows\CloudContent",
        value_name: "DisableTailoredExperiencesWithDiagnosticData",
        conflict_value: Some(1),
    }];
    const POL_ADV_ID: &[PolicySpec] = &[PolicySpec {
        hive: Hive::Hklm,
        subkey: r"SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo",
        value_name: "DisabledByGroupPolicy",
        conflict_value: Some(1),
    }];
    const POL_SOFT_LANDING: &[PolicySpec] = &[PolicySpec {
        hive: Hive::Hklm,
        subkey: r"SOFTWARE\Policies\Microsoft\Windows\CloudContent",
        value_name: "DisableSoftLanding",
        conflict_value: Some(1),
    }];
    const POL_CONSUMER: &[PolicySpec] = &[PolicySpec {
        hive: Hive::Hklm,
        subkey: r"SOFTWARE\Policies\Microsoft\Windows\CloudContent",
        value_name: "DisableWindowsConsumerFeatures",
        conflict_value: Some(1),
    }];
    const POL_SEARCH_HIGHLIGHTS: &[PolicySpec] = &[PolicySpec {
        hive: Hive::Hklm,
        subkey: r"SOFTWARE\Policies\Microsoft\Windows\Windows Search",
        value_name: "EnableDynamicContentInWSB",
        conflict_value: Some(0),
    }];

    const PRIVACY_SPECS: &[RegSpec] = &[
        RegSpec {
            handler: "hklm_allow_telemetry",
            hive: Hive::Hklm,
            subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection",
            value_name: "AllowTelemetry",
            apply_value: 1,
            policies: POL_TELEMETRY,
        },
        RegSpec {
            handler: "hkcu_feedback_frequency",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Siuf\Rules",
            value_name: "NumberOfSIUFInPeriod",
            apply_value: 0,
            policies: POL_FEEDBACK,
        },
        RegSpec {
            handler: "hkcu_tailored_experiences",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\Privacy",
            value_name: "TailoredExperiencesWithDiagnosticDataEnabled",
            apply_value: 0,
            policies: POL_TAILORED,
        },
        RegSpec {
            handler: "hkcu_advertising_id",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
            value_name: "Enabled",
            apply_value: 0,
            policies: POL_ADV_ID,
        },
        RegSpec {
            handler: "hkcu_tips_suggestions",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            value_name: "SubscribedContent-338389Enabled",
            apply_value: 0,
            policies: POL_SOFT_LANDING,
        },
        RegSpec {
            handler: "hkcu_scoobe_engagement",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement",
            value_name: "ScoobeSystemSettingEnabled",
            apply_value: 0,
            policies: &[],
        },
        RegSpec {
            handler: "hkcu_silent_installed_apps",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            value_name: "SilentInstalledAppsEnabled",
            apply_value: 0,
            policies: POL_CONSUMER,
        },
        RegSpec {
            handler: "hkcu_soft_landing",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            value_name: "SoftLandingEnabled",
            apply_value: 0,
            policies: POL_SOFT_LANDING,
        },
        RegSpec {
            handler: "hkcu_start_recommendations",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            value_name: "Start_IrisRecommendations",
            apply_value: 0,
            policies: &[],
        },
        RegSpec {
            handler: "hkcu_settings_content",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            value_name: "SubscribedContent-338393Enabled",
            apply_value: 0,
            policies: POL_CONSUMER,
        },
        RegSpec {
            handler: "hkcu_search_highlights",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\SearchSettings",
            value_name: "IsDynamicSearchBoxEnabled",
            apply_value: 0,
            policies: POL_SEARCH_HIGHLIGHTS,
        },
        RegSpec {
            handler: "hkcu_search_store_suggestions",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\SearchSettings",
            value_name: "IsStoreSuggestionsEnabled",
            apply_value: 0,
            policies: &[],
        },
        RegSpec {
            handler: "hklm_activity_history",
            hive: Hive::Hklm,
            subkey: r"SOFTWARE\Policies\Microsoft\Windows\System",
            value_name: "PublishUserActivities",
            apply_value: 0,
            policies: &[],
        },
        RegSpec {
            handler: "hkcu_app_launch_tracking",
            hive: Hive::Hkcu,
            subkey: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            value_name: "Start_TrackProgs",
            apply_value: 0,
            policies: &[],
        },
    ];

    pub fn find_spec(handler: &str) -> Result<&'static RegSpec, String> {
        PRIVACY_SPECS
            .iter()
            .find(|s| s.handler == handler)
            .ok_or_else(|| format!("unsupported handler '{handler}'"))
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn check_policies(policies: &[PolicySpec]) -> Result<Option<String>, String> {
        for pol in policies {
            match read_dword_at(pol.hive, pol.subkey, pol.value_name) {
                Ok(RegSnapshot::Dword { value }) => {
                    if super::policy_value_conflicts(value, pol.conflict_value) {
                        return Ok(Some(format!(
                            "{}\\{} [{}]={value}",
                            pol.hive.label(),
                            pol.subkey,
                            pol.value_name
                        )));
                    }
                }
                Ok(RegSnapshot::Absent) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    pub struct CurrentVersion {
        pub edition_id: String,
        pub display_version: String,
        pub build: u32,
        pub ubr: u32,
    }

    struct KeyGuard(HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    pub fn read_dword_at(hive: Hive, subkey: &str, value_name: &str) -> Result<RegSnapshot, String> {
        let subkey_w = to_wide(subkey);
        let value_w = to_wide(value_name);
        let mut key = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                hive.root(),
                PCWSTR(subkey_w.as_ptr()),
                Some(0),
                KEY_READ,
                &mut key,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(RegSnapshot::Absent);
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "RegOpenKeyExW({}\\{subkey}) failed: {}",
                hive.label(),
                status.0
            ));
        }
        let _guard = KeyGuard(key);

        let mut buf = [0u8; 4];
        let mut size: u32 = 4;
        let mut val_type = REG_VALUE_TYPE::default();
        let status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(value_w.as_ptr()),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(RegSnapshot::Absent);
        }
        if status != ERROR_SUCCESS || val_type != REG_DWORD || size != 4 {
            return Err(format!(
                "RegQueryValueExW({value_name}) failed: {}",
                status.0
            ));
        }
        Ok(RegSnapshot::Dword {
            value: u32::from_le_bytes(buf),
        })
    }

    pub fn write_dword_at(
        hive: Hive,
        subkey: &str,
        value_name: &str,
        target: &RegSnapshot,
    ) -> Result<(), String> {
        let subkey_w = to_wide(subkey);
        let value_w = to_wide(value_name);
        let mut key = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                hive.root(),
                PCWSTR(subkey_w.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!(
                "RegCreateKeyExW({}\\{subkey}) failed: {}",
                hive.label(),
                status.0
            ));
        }
        let _guard = KeyGuard(key);

        match target {
            RegSnapshot::Absent => {
                let status = unsafe { RegDeleteValueW(key, PCWSTR(value_w.as_ptr())) };
                if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
                    return Err(format!(
                        "RegDeleteValueW({value_name}) failed: {}",
                        status.0
                    ));
                }
            }
            RegSnapshot::Dword { value } => {
                let bytes = value.to_le_bytes();
                let status = unsafe {
                    RegSetValueExW(key, PCWSTR(value_w.as_ptr()), Some(0), REG_DWORD, Some(&bytes))
                };
                if status != ERROR_SUCCESS {
                    return Err(format!(
                        "RegSetValueExW({value_name}) failed: {}",
                        status.0
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn read_current_version() -> Result<CurrentVersion, String> {
        let mut key = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
                Some(0),
                KEY_READ,
                &mut key,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed: {}", status.0));
        }
        let _guard = KeyGuard(key);

        let build_str = query_string(key, w!("CurrentBuildNumber"))?;
        let build = build_str
            .parse::<u32>()
            .map_err(|e| format!("invalid CurrentBuildNumber '{build_str}': {e}"))?;
        let ubr = query_dword(key, w!("UBR")).unwrap_or(0);
        let edition_id = query_string(key, w!("EditionID"))?;
        let display_version = query_string(key, w!("DisplayVersion")).unwrap_or_default();

        Ok(CurrentVersion {
            edition_id,
            display_version,
            build,
            ubr,
        })
    }

    pub fn read_native_arch() -> &'static str {
        let mut info = SYSTEM_INFO::default();
        unsafe { GetNativeSystemInfo(&mut info) };
        let arch = unsafe { info.Anonymous.Anonymous.wProcessorArchitecture };
        match arch {
            PROCESSOR_ARCHITECTURE_AMD64 => "x64",
            PROCESSOR_ARCHITECTURE_ARM64 => "arm64",
            PROCESSOR_ARCHITECTURE_INTEL => "x86",
            _ => "unknown",
        }
    }

    pub fn read_current_token_info() -> Result<(String, bool), String> {
        let mut token = HANDLE::default();
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
            .map_err(|e| format!("OpenProcessToken failed: {e}"))?;
        let _guard = HandleGuard(token);

        let sid = query_user_sid(token)?;
        let is_elevated = query_elevation(token)?;
        Ok((sid, is_elevated))
    }

    fn query_user_sid(token: HANDLE) -> Result<String, String> {
        let mut needed: u32 = 0;
        let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
        if needed == 0 {
            return Err("GetTokenInformation(TokenUser) returned size 0".to_string());
        }

        let mut buf = vec![0u8; needed as usize];
        unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as *mut _),
                needed,
                &mut needed,
            )
        }
        .map_err(|e| format!("GetTokenInformation(TokenUser) failed: {e}"))?;

        let user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
        let mut sid_ptr = PWSTR::null();
        unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid_ptr) }
            .map_err(|e| format!("ConvertSidToStringSidW failed: {e}"))?;

        let sid = unsafe { sid_ptr.to_string() }
            .map_err(|e| format!("invalid UTF-16 SID string: {e}"));
        unsafe {
            let _ = LocalFree(Some(HLOCAL(sid_ptr.0 as *mut _)));
        }
        sid
    }

    fn query_elevation(token: HANDLE) -> Result<bool, String> {
        let mut elevation = TOKEN_ELEVATION::default();
        let mut needed: u32 = 0;
        unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut elevation as *mut _ as *mut _),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut needed,
            )
        }
        .map_err(|e| format!("GetTokenInformation(TokenElevation) failed: {e}"))?;
        Ok(elevation.TokenIsElevated != 0)
    }

    fn query_string(key: HKEY, name: PCWSTR) -> Result<String, String> {
        let mut size: u32 = 0;
        let mut val_type = REG_VALUE_TYPE::default();
        let status =
            unsafe { RegQueryValueExW(key, name, None, Some(&mut val_type), None, Some(&mut size)) };
        if status != ERROR_SUCCESS || size == 0 {
            return Err(format!("RegQueryValueExW size query failed: {}", status.0));
        }
        if val_type != REG_SZ {
            return Err(format!("expected REG_SZ, got type {}", val_type.0));
        }

        let mut buf = vec![0u8; size as usize];
        let status = unsafe {
            RegQueryValueExW(
                key,
                name,
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegQueryValueExW failed: {}", status.0));
        }

        let words: Vec<u16> = buf[..size as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let trimmed = words.split(|&w| w == 0).next().unwrap_or(&[]);
        Ok(String::from_utf16_lossy(trimmed))
    }

    fn query_dword(key: HKEY, name: PCWSTR) -> Result<u32, String> {
        let mut buf = [0u8; 4];
        let mut size: u32 = 4;
        let mut val_type = REG_VALUE_TYPE::default();
        let status = unsafe {
            RegQueryValueExW(
                key,
                name,
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS || val_type != REG_DWORD || size != 4 {
            return Err(format!("RegQueryValueExW DWORD failed: {}", status.0));
        }
        Ok(u32::from_le_bytes(buf))
    }
}
