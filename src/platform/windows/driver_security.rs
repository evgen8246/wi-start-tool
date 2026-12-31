use serde::Deserialize;

use crate::core::{validate_new_restore_point, RestorePoint, RestorePointEvidence};

pub trait DriverSecurityCommandRunner {
    fn run(&self, script: &str) -> Result<String, String>;
}

struct PowerShellRunner;

impl DriverSecurityCommandRunner for PowerShellRunner {
    fn run(&self, script: &str) -> Result<String, String> {
        let command = format!(
            "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false); try {{ & {{ {script} }} }} catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}"
        );
        let output = std::process::Command::new("powershell.exe")
            .env_remove("PSModulePath")
            .args(["-NoProfile", "-NonInteractive", "-Command", &command])
            .output()
            .map_err(|error| format!("failed to run Windows driver safety check: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "Windows driver safety check failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedPackage {
    pub sha256: String,
    pub publisher: String,
}

#[derive(Deserialize)]
struct RawRestorePoint {
    #[serde(alias = "SequenceNumber")]
    sequence: u32,
    #[serde(alias = "Description")]
    description: String,
}

#[derive(Deserialize)]
struct RawPackage {
    status: String,
    publisher: String,
    sha256: String,
}

pub fn parse_new_restore_point(
    before: &[RestorePoint],
    json: &str,
    expected_description: &str,
) -> Result<RestorePointEvidence, String> {
    let after: Vec<RestorePoint> = serde_json::from_str::<Vec<RawRestorePoint>>(json)
        .map_err(|error| format!("invalid restore point response: {error}"))?
        .into_iter()
        .map(|point| RestorePoint {
            sequence: point.sequence,
            description: point.description,
        })
        .collect();
    let sequence = validate_new_restore_point(
        &before
            .iter()
            .map(|point| point.sequence)
            .collect::<Vec<_>>(),
        &after,
        expected_description,
    )?;
    Ok(RestorePointEvidence {
        sequence,
        description: expected_description.to_string(),
    })
}

pub fn verify_signed_package_json(
    json: &str,
    expected_publisher: &str,
) -> Result<VerifiedPackage, String> {
    let raw: RawPackage = serde_json::from_str(json)
        .map_err(|error| format!("invalid package signature response: {error}"))?;
    if !raw.status.eq_ignore_ascii_case("valid") {
        return Err(format!("package signature status is {}", raw.status));
    }
    if raw.publisher.trim().is_empty()
        || !raw
            .publisher
            .trim()
            .eq_ignore_ascii_case(expected_publisher.trim())
    {
        return Err("package signer does not match the expected publisher".to_string());
    }
    if raw.sha256.len() != 64 || !raw.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("package SHA-256 is missing or malformed".to_string());
    }
    Ok(VerifiedPackage {
        sha256: raw.sha256.to_ascii_uppercase(),
        publisher: raw.publisher,
    })
}

pub fn verify_package_unchanged(
    before: &VerifiedPackage,
    current: &VerifiedPackage,
) -> Result<(), String> {
    if !before.sha256.eq_ignore_ascii_case(&current.sha256) {
        return Err("package SHA-256 changed after verification".to_string());
    }
    if !before.publisher.eq_ignore_ascii_case(&current.publisher) {
        return Err("package publisher changed after verification".to_string());
    }
    Ok(())
}

pub struct WindowsDriverSecurity;

impl WindowsDriverSecurity {
    pub fn verify_signed_package_live(
        &self,
        path: &str,
        expected_publisher: &str,
    ) -> Result<VerifiedPackage, String> {
        self.verify_signed_package(&PowerShellRunner, path, expected_publisher)
    }

    pub fn create_restore_point(&self, description: &str) -> Result<RestorePointEvidence, String> {
        self.create_restore_point_with(&PowerShellRunner, description)
    }

    pub fn create_restore_point_with(
        &self,
        runner: &dyn DriverSecurityCommandRunner,
        description: &str,
    ) -> Result<RestorePointEvidence, String> {
        if description.trim().is_empty() || description.len() > 200 {
            return Err("restore point description is empty or too long".to_string());
        }
        let escaped = description.replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference='Stop'; $before=@(Get-CimInstance -Namespace root/default -ClassName SystemRestore | Select-Object -ExpandProperty SequenceNumber); Checkpoint-Computer -Description '{escaped}' -RestorePointType MODIFY_SETTINGS -WarningVariable restoreWarnings -WarningAction SilentlyContinue; $after=@(Get-CimInstance -Namespace root/default -ClassName SystemRestore | Where-Object {{ $_.Description -eq '{escaped}' -and $before -notcontains $_.SequenceNumber }} | Select-Object SequenceNumber,Description); if ($after.Count -eq 0 -and $restoreWarnings) {{ throw ($restoreWarnings -join ' ') }}; ConvertTo-Json -InputObject @($after) -Compress"
        );
        let output = runner.run(&script)?;
        parse_new_restore_point(&[], &output, description)
    }

    pub fn verify_signed_package(
        &self,
        runner: &dyn DriverSecurityCommandRunner,
        path: &str,
        expected_publisher: &str,
    ) -> Result<VerifiedPackage, String> {
        if path.trim().is_empty() || expected_publisher.trim().is_empty() {
            return Err("package path and expected publisher are required".to_string());
        }
        let escaped_path = path.replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference='Stop'; Import-Module Microsoft.PowerShell.Security -ErrorAction Stop; $item=Get-Item -LiteralPath '{escaped_path}'; $signature=Get-AuthenticodeSignature -FilePath $item.FullName; $publisher=''; if ($signature.SignerCertificate) {{ $publisher=$signature.SignerCertificate.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false) }}; [ordered]@{{ status=[string]$signature.Status; publisher=$publisher; sha256=(Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash }} | ConvertTo-Json -Compress"
        );
        verify_signed_package_json(&runner.run(&script)?, expected_publisher)
    }

    pub fn verify_before_launch(
        &self,
        runner: &dyn DriverSecurityCommandRunner,
        path: &str,
        expected_publisher: &str,
        first_check: &VerifiedPackage,
    ) -> Result<VerifiedPackage, String> {
        let current = self.verify_signed_package(runner, path, expected_publisher)?;
        verify_package_unchanged(first_check, &current)?;
        Ok(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FixtureRunner(RefCell<String>, Result<String, String>);

    impl DriverSecurityCommandRunner for FixtureRunner {
        fn run(&self, script: &str) -> Result<String, String> {
            *self.0.borrow_mut() = script.to_string();
            self.1.clone()
        }
    }

    #[test]
    fn restore_point_requires_one_new_matching_sequence() {
        let before = vec![RestorePoint {
            sequence: 10,
            description: "old".into(),
        }];
        let evidence = parse_new_restore_point(
            &before,
            r#"[{"sequence":10,"description":"old"},{"sequence":11,"description":"driver run"}]"#,
            "driver run",
        )
        .unwrap();
        assert_eq!(evidence.sequence, 11);
        assert!(parse_new_restore_point(&before, "[]", "driver run").is_err());
        assert!(parse_new_restore_point(
            &before,
            r#"[{"sequence":11,"description":"driver run"},{"sequence":12,"description":"driver run"}]"#,
            "driver run",
        ).is_err());
    }

    #[test]
    fn package_requires_valid_signature_exact_publisher_and_hash() {
        let good = format!(
            r#"{{"status":"Valid","publisher":"Acme","sha256":"{}"}}"#,
            "a".repeat(64)
        );
        assert_eq!(
            verify_signed_package_json(&good, "acme").unwrap().sha256,
            "A".repeat(64)
        );
        assert!(verify_signed_package_json(&good.replace("Valid", "NotSigned"), "Acme").is_err());
        assert!(verify_signed_package_json(&good, "Other Publisher").is_err());
        assert!(verify_signed_package_json(
            r#"{"status":"Valid","publisher":"Acme","sha256":"bad"}"#,
            "Acme"
        )
        .is_err());
        let first = verify_signed_package_json(&good, "Acme").unwrap();
        let changed =
            verify_signed_package_json(&good.replace(&"a".repeat(64), &"b".repeat(64)), "Acme")
                .unwrap();
        assert!(verify_package_unchanged(&first, &changed).is_err());
    }

    #[test]
    fn powershell_runner_is_fixtureable_and_escapes_restore_description() {
        let runner = FixtureRunner(
            RefCell::new(String::new()),
            Ok(r#"[{"SequenceNumber":51,"Description":"plan's restore point"}]"#.into()),
        );
        let result = WindowsDriverSecurity
            .create_restore_point_with(&runner, "plan's restore point")
            .unwrap();
        assert_eq!(result.sequence, 51);
        assert!(runner.0.borrow().contains("plan''s restore point"));
        assert!(runner.0.borrow().contains("-WarningAction SilentlyContinue"));
        assert!(runner.0.borrow().contains("throw ($restoreWarnings -join ' ')"));
    }
}
