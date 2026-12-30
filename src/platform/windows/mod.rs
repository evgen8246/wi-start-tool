use crate::core::{Action, RegSnapshot, StateBackend, SystemInfo, SystemProbe};

pub struct WindowsProbe;

/// Derives OS display name from build number; registry ProductName reports "Windows 10" on Win11.
pub fn os_name_from_build(build: u32) -> &'static str {
    if build >= 22000 {
        "Windows 11"
    } else {
        "Windows 10"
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
        match action.handler.as_str() {
            "hkcu_advertising_id" => win32::read_advertising_id(),
            other => Err(format!("unsupported handler '{other}'")),
        }
    }

    fn apply_action(&self, action: &Action) -> Result<RegSnapshot, String> {
        match action.handler.as_str() {
            "hkcu_advertising_id" => {
                win32::write_advertising_id(&RegSnapshot::Dword { value: 0 })?;
                win32::read_advertising_id()
            }
            other => Err(format!("unsupported handler '{other}'")),
        }
    }

    fn restore_state(&self, action: &Action, target: &RegSnapshot) -> Result<RegSnapshot, String> {
        match action.handler.as_str() {
            "hkcu_advertising_id" => {
                win32::write_advertising_id(target)?;
                win32::read_advertising_id()
            }
            other => Err(format!("unsupported handler '{other}'")),
        }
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

    const ADV_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo");
    const ADV_VAL: PCWSTR = w!("Enabled");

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

    pub fn read_advertising_id() -> Result<RegSnapshot, String> {
        let mut key = HKEY::default();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, ADV_KEY, Some(0), KEY_READ, &mut key) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(RegSnapshot::Absent);
        }
        if status != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW(AdvertisingInfo) failed: {}", status.0));
        }
        let _guard = KeyGuard(key);

        let mut buf = [0u8; 4];
        let mut size: u32 = 4;
        let mut val_type = REG_VALUE_TYPE::default();
        let status = unsafe {
            RegQueryValueExW(
                key,
                ADV_VAL,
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
            return Err(format!("RegQueryValueExW(Enabled) failed: {}", status.0));
        }
        Ok(RegSnapshot::Dword {
            value: u32::from_le_bytes(buf),
        })
    }

    pub fn write_advertising_id(target: &RegSnapshot) -> Result<(), String> {
        let mut key = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                ADV_KEY,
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
            return Err(format!("RegCreateKeyExW(AdvertisingInfo) failed: {}", status.0));
        }
        let _guard = KeyGuard(key);

        match target {
            RegSnapshot::Absent => {
                let status = unsafe { RegDeleteValueW(key, ADV_VAL) };
                if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
                    return Err(format!("RegDeleteValueW(Enabled) failed: {}", status.0));
                }
            }
            RegSnapshot::Dword { value } => {
                let bytes = value.to_le_bytes();
                let status =
                    unsafe { RegSetValueExW(key, ADV_VAL, Some(0), REG_DWORD, Some(&bytes)) };
                if status != ERROR_SUCCESS {
                    return Err(format!("RegSetValueExW(Enabled) failed: {}", status.0));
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
