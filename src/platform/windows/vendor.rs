use super::driver_security::WindowsDriverSecurity;
use crate::core::{
    device_is_firmware, validate_vendor_download, DriverVendor, HardwareDevice,
    VendorDownloadEvidence,
};
pub const PAGE:&str="https://www.intel.com/content/www/us/en/download/19351/924596/windows-10-and-windows-11-wi-fi-drivers-for-intel-wireless-adapters.html";
pub const HASH: &str = "BB12E73A4AB80B0A2CC61BC69AF9DB50C8DBA1F1D148F3F608645D1B68B2653A";
const MODEL: &str = "Intel(R) Wi-Fi 6E AX210 160MHz";
pub fn supported(d: &HardwareDevice) -> bool {
    !device_is_firmware(d)
        && d.name.eq_ignore_ascii_case(MODEL)
        && d.class.eq_ignore_ascii_case("net")
        && d.hardware_ids.iter().any(|id| {
            id.to_ascii_uppercase()
                .starts_with(r"PCI\VEN_8086&DEV_2725&")
        })
}
pub fn download(d: &HardwareDevice) -> Result<String, String> {
    if !supported(d) {
        return Err("Модель не подтверждена".into());
    }
    let dir = std::env::temp_dir().join(format!(
        "wi-ax210-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("WiFi-24.60.0.exe");
    let result = (|| {
        let output = std::process::Command::new("powershell.exe")
            .env_remove("PSModulePath")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("vendor.ps1"),
            ])
            .env("WI_OUT", &path)
            .env("WI_HASH", HASH)
            .env("WI_PAGE", PAGE)
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("Загрузка недоступна или пакет изменился".into());
        }
        let url = String::from_utf8_lossy(&output.stdout);
        let file = path.to_str().ok_or("Недопустимый путь")?;
        let v = WindowsDriverSecurity.verify_signed_package_live(file, "Intel Corporation")?;
        if !v.sha256.eq_ignore_ascii_case(HASH) {
            return Err("SHA-256 не совпадает".into());
        }
        validate_vendor_download(&VendorDownloadEvidence {
            vendor: DriverVendor::Intel,
            selected_instance_id: &d.instance_id,
            downloaded_instance_id: &d.instance_id,
            selected_model: &d.name,
            downloaded_model: MODEL,
            initial_url: PAGE,
            redirect_urls: &[],
            final_url: url.trim(),
            bytes: path.metadata().map_err(|e| e.to_string())?.len(),
            sha256: &v.sha256,
            signature_valid: true,
            signer: &v.publisher,
        })?;
        Ok(file.to_owned())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir(dir);
    }
    result
}

#[test]
fn package_requires_model_class_and_hardware_id() {
    let mut report=super::hardware::parse_hardware_json(r#"{"devices":{"name":"Intel(R) Wi-Fi 6E AX210 160MHz","class":"Net","hardware_ids":["PCI\\VEN_8086&DEV_2725&SUBSYS_0001"]}}"#).unwrap();
    let device = &mut report.devices[0];
    assert!(supported(device));
    device.name = "AX211".into();
    assert!(!supported(device));
    device.name = MODEL.into();
    device.hardware_ids.clear();
    assert!(!supported(device));
}
