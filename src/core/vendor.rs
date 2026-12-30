use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverVendor {
    Amd,
    Nvidia,
    Intel,
    Realtek,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VendorSupportPage {
    pub vendor: DriverVendor,
    pub display_name: &'static str,
    pub url: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorDownloadEvidence<'a> {
    pub vendor: DriverVendor,
    pub selected_instance_id: &'a str,
    pub downloaded_instance_id: &'a str,
    pub selected_model: &'a str,
    pub downloaded_model: &'a str,
    pub initial_url: &'a str,
    pub redirect_urls: &'a [String],
    pub final_url: &'a str,
    pub bytes: u64,
    pub sha256: &'a str,
    pub signature_valid: bool,
    pub signer: &'a str,
}

pub fn validate_vendor_download(evidence: &VendorDownloadEvidence<'_>) -> Result<(), String> {
    if evidence.selected_instance_id.trim().is_empty()
        || !evidence
            .selected_instance_id
            .eq_ignore_ascii_case(evidence.downloaded_instance_id)
    {
        return Err("vendor package is not bound to the selected device".into());
    }
    if evidence.selected_model.trim().is_empty()
        || !evidence.selected_model.trim().eq_ignore_ascii_case(evidence.downloaded_model.trim())
    {
        return Err("vendor package does not match the confirmed device model".into());
    }
    if !official_vendor_url(evidence.vendor, evidence.initial_url)
        || !official_vendor_url(evidence.vendor, evidence.final_url)
        || evidence
            .redirect_urls
            .iter()
            .any(|url| !official_vendor_url(evidence.vendor, url))
    {
        return Err("vendor download or redirect left the official HTTPS domain".into());
    }
    if evidence.bytes == 0 || !is_sha256(evidence.sha256) {
        return Err("vendor package is empty or has an invalid SHA-256".into());
    }
    if !evidence.signature_valid || !evidence.signer_matches_vendor() {
        return Err("vendor package signature is invalid or signer does not match".into());
    }
    Ok(())
}

impl VendorDownloadEvidence<'_> {
    fn signer_matches_vendor(&self) -> bool {
        self.signer
            .trim()
            .eq_ignore_ascii_case(expected_vendor_signer(self.vendor))
    }
}

pub fn expected_vendor_signer(vendor: DriverVendor) -> &'static str {
    match vendor {
        DriverVendor::Amd => "Advanced Micro Devices, Inc.",
        DriverVendor::Nvidia => "NVIDIA Corporation",
        DriverVendor::Intel => "Intel Corporation",
        DriverVendor::Realtek => "Realtek Semiconductor Corp.",
    }
}

fn official_vendor_url(vendor: DriverVendor, url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if host.contains('@') || host.contains(':') || host.is_empty() {
        return false;
    }
    let root = match vendor {
        DriverVendor::Amd => "amd.com",
        DriverVendor::Nvidia => "nvidia.com",
        DriverVendor::Intel => "intel.com",
        DriverVendor::Realtek => "realtek.com",
    };
    host == root || host.ends_with(&format!(".{root}"))
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub const VENDOR_SUPPORT_PAGES: [VendorSupportPage; 4] = [
    VendorSupportPage {
        vendor: DriverVendor::Amd,
        display_name: "AMD",
        url: "https://www.amd.com/en/support/download/drivers.html",
    },
    VendorSupportPage {
        vendor: DriverVendor::Nvidia,
        display_name: "NVIDIA",
        url: "https://www.nvidia.com/en-us/drivers/",
    },
    VendorSupportPage {
        vendor: DriverVendor::Intel,
        display_name: "Intel",
        url: "https://www.intel.com/content/www/us/en/download-center/home.html",
    },
    VendorSupportPage {
        vendor: DriverVendor::Realtek,
        display_name: "Realtek",
        url: "https://www.realtek.com/Download/Index?lang=en",
    },
];

pub fn detect_driver_vendor(name: &str) -> Option<DriverVendor> {
    let name = name.to_ascii_lowercase();
    if name.contains("amd") || name.contains("advanced micro devices") {
        Some(DriverVendor::Amd)
    } else if name.contains("nvidia") {
        Some(DriverVendor::Nvidia)
    } else if name.contains("intel") {
        Some(DriverVendor::Intel)
    } else if name.contains("realtek") {
        Some(DriverVendor::Realtek)
    } else {
        None
    }
}

pub fn detect_device_vendor(
    installed_provider: Option<&str>,
    manufacturer: &str,
) -> Option<DriverVendor> {
    installed_provider
        .and_then(detect_driver_vendor)
        .or_else(|| detect_driver_vendor(manufacturer))
}

pub fn official_support_page(vendor: DriverVendor) -> &'static VendorSupportPage {
    VENDOR_SUPPORT_PAGES
        .iter()
        .find(|page| page.vendor == vendor)
        .expect("all supported vendors have an official support page")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_detection_uses_official_support_pages_only() {
        assert_eq!(detect_driver_vendor("Advanced Micro Devices, Inc."), Some(DriverVendor::Amd));
        assert_eq!(detect_driver_vendor("NVIDIA Corporation"), Some(DriverVendor::Nvidia));
        assert_eq!(detect_driver_vendor("Intel(R)"), Some(DriverVendor::Intel));
        assert_eq!(detect_driver_vendor("Realtek Semiconductor"), Some(DriverVendor::Realtek));
        assert_eq!(detect_driver_vendor("Unknown OEM"), None);
        assert_eq!(
            detect_device_vendor(Some("Microsoft"), "Advanced Micro Devices, Inc."),
            Some(DriverVendor::Amd)
        );
        assert_eq!(
            detect_device_vendor(Some("NVIDIA Corporation"), "Microsoft"),
            Some(DriverVendor::Nvidia)
        );
        assert!(VENDOR_SUPPORT_PAGES.iter().all(|page| page.url.starts_with("https://")));
    }

    #[test]
    fn vendor_download_requires_exact_device_official_redirect_signature_and_hash() {
        let redirects = vec!["https://download.amd.com/drivers/driver.exe".into()];
        let evidence = VendorDownloadEvidence {
            vendor: DriverVendor::Amd,
            selected_instance_id: "PCI\\GPU\\0",
            downloaded_instance_id: "pci\\gpu\\0",
            selected_model: "Radeon 9900",
            downloaded_model: "radeon 9900",
            initial_url: "https://www.amd.com/download",
            redirect_urls: &redirects,
            final_url: "https://download.amd.com/drivers/driver.exe",
            bytes: 42,
            sha256: &"a".repeat(64),
            signature_valid: true,
            signer: "Advanced Micro Devices, Inc.",
        };
        assert!(validate_vendor_download(&evidence).is_ok());
        assert!(validate_vendor_download(&VendorDownloadEvidence {
            final_url: "https://amd.com.attacker.invalid/driver.exe",
            ..evidence.clone()
        }).is_err());
        assert!(validate_vendor_download(&VendorDownloadEvidence {
            signer: "Unknown Publisher",
            ..evidence
        }).is_err());
    }
}
