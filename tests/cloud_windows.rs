#![cfg(windows)]
use wi_start_tool::platform::windows::{
    driver_security::WindowsDriverSecurity, wua::WindowsUpdateBackend,
};

#[test]
#[ignore = "requires online Windows Update"]
fn online_search() {
    let result = WindowsUpdateBackend.search_driver_updates().unwrap();
    println!("WUA returned {} updates", result.updates.len());
}

#[test]
fn signed_file_and_tampering() {
    let exe = std::env::current_exe().unwrap();
    let path = exe.with_extension("probe.exe");
    let source =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/cmd.exe");
    let verify = |publisher: &str| {
        WindowsDriverSecurity.verify_signed_package_live(path.to_str().unwrap(), publisher)
    };
    std::fs::copy(source, &path).unwrap();
    verify("Microsoft Windows").unwrap();
    assert!(verify("Unexpected Publisher").is_err());
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[2048] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert!(verify("Microsoft Windows").is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn restore_point_wire_format_from_windows_powershell() {
    use wi_start_tool::platform::windows::driver_security::parse_new_restore_point;
    let output = std::process::Command::new("powershell.exe")
        .env_remove("PSModulePath")
        .args([
            "-NoProfile", "-NonInteractive", "-Command",
            "$point=[pscustomobject]@{SequenceNumber=42;Description='CI restore fixture'}; $after=@($point | Select-Object SequenceNumber,Description); ConvertTo-Json -InputObject @($after) -Compress",
        ])
        .output().unwrap();
    assert!(output.status.success());
    let evidence = parse_new_restore_point(
        &[],
        std::str::from_utf8(&output.stdout).unwrap(),
        "CI restore fixture",
    )
    .unwrap();
    assert_eq!(evidence.sequence, 42);
}
