use serde::{de::DeserializeOwned, Deserialize, Deserializer};

use crate::core::{
    BoardInfo, CpuInfo, DiskInfo, DriverEntry, HardwareDevice, HardwareReport, InstalledDriver,
    ProblemDevice, RamStick, HARDWARE_SCHEMA_VERSION,
};

#[derive(Default, Deserialize)]
struct RawCpu {
    #[serde(default)]
    name: String,
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    cores: u32,
    #[serde(default)]
    threads: u32,
    #[serde(default)]
    max_clock_mhz: u32,
}

#[derive(Default, Deserialize)]
struct RawBoard {
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    product: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    bios_vendor: String,
    #[serde(default)]
    bios_version: String,
    #[serde(default)]
    bios_date: String,
}

#[derive(Default, Deserialize)]
struct RawRam {
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    part_number: String,
    #[serde(default)]
    capacity_bytes: u64,
    #[serde(default)]
    speed_mhz: u32,
}

#[derive(Default, Deserialize)]
struct RawDisk {
    #[serde(default)]
    model: String,
    #[serde(default)]
    bus_type: String,
    #[serde(default)]
    media_type: String,
    #[serde(default)]
    size_bytes: u64,
    #[serde(default)]
    firmware: String,
}

#[derive(Default, Deserialize)]
struct RawProblem {
    #[serde(default)]
    name: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    problem_code: u32,
    #[serde(default)]
    instance_id: String,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_hardware_ids")]
    hardware_ids: Vec<String>,
}

#[derive(Default, Deserialize)]
struct RawDriver {
    #[serde(default)]
    device_class: String,
    #[serde(default)]
    device_name: String,
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    hardware_id: String,
}

#[derive(Default, Deserialize)]
struct RawInstalledDriver {
    #[serde(default)]
    provider: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    inf_name: String,
    #[serde(default)]
    manufacturer: String,
}

#[derive(Default, Deserialize)]
struct RawDevice {
    #[serde(default)]
    instance_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_hardware_ids")]
    hardware_ids: Vec<String>,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_compatible_ids")]
    compatible_ids: Vec<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    problem_code: Option<u32>,
    #[serde(default)]
    installed_driver: Option<RawInstalledDriver>,
}

#[derive(Default, Deserialize)]
struct RawHardware {
    #[serde(default)]
    board: RawBoard,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_one_or_many")]
    cpus: Vec<RawCpu>,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_one_or_many")]
    ram: Vec<RawRam>,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_one_or_many")]
    disks: Vec<RawDisk>,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_one_or_many")]
    problem_devices: Vec<RawProblem>,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_one_or_many")]
    key_drivers: Vec<RawDriver>,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_one_or_many")]
    devices: Vec<RawDevice>,
    #[serde(default)]
    #[serde(deserialize_with = "deserialize_inventory_errors")]
    inventory_errors: Vec<String>,
}

fn deserialize_hardware_ids<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    parse_compatible_ids(value)
        .map_err(|error| serde::de::Error::custom(format!("hardware_ids: {error}")))
}

fn deserialize_compatible_ids<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    parse_compatible_ids(value)
        .map_err(|error| serde::de::Error::custom(format!("compatible_ids: {error}")))
}

fn parse_compatible_ids(value: serde_json::Value) -> Result<Vec<String>, String> {
    match value {
        serde_json::Value::Null => Ok(Vec::new()),
        serde_json::Value::String(value) => Ok(vec![value]),
        serde_json::Value::Array(values) => values
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                parse_compatible_ids(value).map_err(|error| format!("invalid list item {index}: {error}"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|nested| nested.into_iter().flatten().collect()),
        serde_json::Value::Object(mut values) => {
            if values.is_empty() {
                return Ok(Vec::new());
            }
            let wrapped = values
                .remove("value")
                .or_else(|| values.remove("Value"));
            match wrapped {
                Some(serde_json::Value::String(value)) if values.is_empty() => Ok(vec![value]),
                Some(other) => Err(format!("unexpected wrapped value: {other}")),
                None => Err(format!("unexpected object value: {}", serde_json::Value::Object(values))),
            }
        }
        other => Err(format!("expected string or singleton object, got {other}")),
    }
}

fn deserialize_inventory_errors<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_one_or_many(deserializer)
        .map_err(|error| serde::de::Error::custom(format!("inventory_errors: {error}")))
}

fn deserialize_one_or_many<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::Null => Ok(Vec::new()),
        serde_json::Value::Array(values) => values
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                serde_json::from_value(value).map_err(|error| {
                    serde::de::Error::custom(format!("invalid list item {index}: {error}"))
                })
            })
            .collect(),
        value => serde_json::from_value(value)
            .map(|value| vec![value])
            .map_err(|error| {
                serde::de::Error::custom(format!("invalid singleton item: {error}"))
            }),
    }
}

pub fn is_generic_microsoft_driver(provider: &str) -> bool {
    provider.trim().eq_ignore_ascii_case("Microsoft")
}

fn clean(s: String) -> String {
    s.trim().to_string()
}

pub fn parse_hardware_json(raw: &str) -> Result<HardwareReport, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty hardware JSON output".to_string());
    }
    let parsed: RawHardware =
        serde_json::from_str(trimmed).map_err(|e| format!("invalid hardware JSON: {e}"))?;

    let mut key_drivers: Vec<DriverEntry> = parsed
        .key_drivers
        .into_iter()
        .filter(|d| !d.device_name.trim().is_empty())
        .map(|d| {
            let provider = clean(d.provider);
            let is_generic_microsoft = is_generic_microsoft_driver(&provider);
            DriverEntry {
                device_class: clean(d.device_class),
                device_name: clean(d.device_name),
                manufacturer: clean(d.manufacturer),
                provider,
                version: clean(d.version),
                date: clean(d.date),
                hardware_id: clean(d.hardware_id),
                is_generic_microsoft,
            }
        })
        .collect();
    key_drivers.sort_by(|a, b| {
        a.device_class
            .cmp(&b.device_class)
            .then_with(|| a.device_name.cmp(&b.device_name))
    });

    Ok(HardwareReport {
        schema_version: HARDWARE_SCHEMA_VERSION,
        board: BoardInfo {
            manufacturer: clean(parsed.board.manufacturer),
            product: clean(parsed.board.product),
            version: clean(parsed.board.version),
            bios_vendor: clean(parsed.board.bios_vendor),
            bios_version: clean(parsed.board.bios_version),
            bios_date: clean(parsed.board.bios_date),
        },
        cpus: parsed
            .cpus
            .into_iter()
            .map(|c| CpuInfo {
                name: clean(c.name),
                manufacturer: clean(c.manufacturer),
                cores: c.cores,
                threads: c.threads,
                max_clock_mhz: c.max_clock_mhz,
            })
            .collect(),
        ram: parsed
            .ram
            .into_iter()
            .map(|r| RamStick {
                manufacturer: clean(r.manufacturer),
                part_number: clean(r.part_number),
                capacity_bytes: r.capacity_bytes,
                speed_mhz: r.speed_mhz,
            })
            .collect(),
        disks: parsed
            .disks
            .into_iter()
            .map(|d| DiskInfo {
                model: clean(d.model),
                bus_type: clean(d.bus_type),
                media_type: clean(d.media_type),
                size_bytes: d.size_bytes,
                firmware: clean(d.firmware),
            })
            .collect(),
        problem_devices: parsed
            .problem_devices
            .into_iter()
            .map(|p| ProblemDevice {
                name: clean(p.name),
                class: clean(p.class),
                manufacturer: clean(p.manufacturer),
                status: clean(p.status),
                problem_code: p.problem_code,
                instance_id: clean(p.instance_id),
                hardware_ids: p
                    .hardware_ids
                    .into_iter()
                    .map(clean)
                    .filter(|s| !s.is_empty())
                    .collect(),
            })
            .collect(),
        key_drivers,
        devices: parsed
            .devices
            .into_iter()
            .map(|device| HardwareDevice {
                instance_id: clean(device.instance_id),
                name: clean(device.name),
                class: clean(device.class),
                manufacturer: clean(device.manufacturer),
                hardware_ids: device
                    .hardware_ids
                    .into_iter()
                    .map(clean)
                    .filter(|value| !value.is_empty())
                    .collect(),
                compatible_ids: device
                    .compatible_ids
                    .into_iter()
                    .map(clean)
                    .filter(|value| !value.is_empty())
                    .collect(),
                status: device.status.map(clean).filter(|value| !value.is_empty()),
                problem_code: device.problem_code,
                installed_driver: device.installed_driver.map(|driver| InstalledDriver {
                    provider: clean(driver.provider),
                    version: clean(driver.version),
                    date: clean(driver.date),
                    inf_name: clean(driver.inf_name),
                    manufacturer: clean(driver.manufacturer),
                }),
            })
            .collect(),
        inventory_errors: parsed
            .inventory_errors
            .into_iter()
            .map(clean)
            .filter(|error| !error.is_empty())
            .collect(),
    })
}

/// Read-only hardware and driver inventory via built-in Windows CIM/PnP APIs.
/// Requires no network access and no extra dependencies.
pub fn probe_hardware() -> Result<HardwareReport, String> {
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
function AsStr($v) { if ($null -eq $v) { '' } else { [string]$v } }
function AsDate($v) { if ($v -is [datetime]) { $v.ToString('yyyy-MM-dd') } else { '' } }

$bb = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$bios = Get-CimInstance Win32_BIOS | Select-Object -First 1
$board = [ordered]@{
  manufacturer = AsStr $bb.Manufacturer
  product      = AsStr $bb.Product
  version      = AsStr $bb.Version
  bios_vendor  = AsStr $bios.Manufacturer
  bios_version = AsStr $bios.SMBIOSBIOSVersion
  bios_date    = AsDate $bios.ReleaseDate
}

$cpus = @(Get-CimInstance Win32_Processor | ForEach-Object {
  [ordered]@{
    name          = AsStr $_.Name
    manufacturer  = AsStr $_.Manufacturer
    cores         = [uint32]($_.NumberOfCores)
    threads       = [uint32]($_.NumberOfLogicalProcessors)
    max_clock_mhz = [uint32]($_.MaxClockSpeed)
  }
})

$ram = @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object {
  $spd = if ($_.ConfiguredClockSpeed) { $_.ConfiguredClockSpeed } else { $_.Speed }
  [ordered]@{
    manufacturer   = AsStr $_.Manufacturer
    part_number    = AsStr $_.PartNumber
    capacity_bytes = [uint64]($_.Capacity)
    speed_mhz      = [uint32]($spd)
  }
})

$pd = @(Get-PhysicalDisk)
$disks = if ($pd.Count -gt 0) {
  @($pd | ForEach-Object {
    [ordered]@{
      model      = AsStr $_.FriendlyName
      bus_type   = AsStr $_.BusType
      media_type = AsStr $_.MediaType
      size_bytes = [uint64]($_.Size)
      firmware   = AsStr $_.FirmwareVersion
    }
  })
} else {
  @(Get-CimInstance Win32_DiskDrive | ForEach-Object {
    [ordered]@{
      model      = AsStr $_.Model
      bus_type   = AsStr $_.InterfaceType
      media_type = 'Unknown'
      size_bytes = [uint64]($_.Size)
      firmware   = AsStr $_.FirmwareRevision
    }
  })
}

$inventory_errors = @()
$pnp = @()
$signed_records = @()
try { $pnp = @(Get-CimInstance -ClassName Win32_PnPEntity -ErrorAction Stop) }
catch { $inventory_errors += "PnP inventory: $($_.Exception.Message)" }
try { $signed_records = @(Get-CimInstance -ClassName Win32_PnPSignedDriver -ErrorAction Stop) }
catch { $inventory_errors += "Signed driver inventory: $($_.Exception.Message)" }

$problem_devices = @($pnp | Where-Object {
  $_.Present -and ($_.ConfigManagerErrorCode -ne 0 -or $_.Status -ne 'OK')
} | ForEach-Object {
  [string[]]$ids = if ($_.HardwareID) { @($_.HardwareID | ForEach-Object { [string]$_ }) } else { @() }
  [ordered]@{
    name         = if ($_.Name) { [string]$_.Name } else { AsStr $_.Description }
    class        = AsStr $_.PNPClass
    manufacturer = AsStr $_.Manufacturer
    status       = AsStr $_.Status
    problem_code = [uint32]($_.ConfigManagerErrorCode)
    instance_id  = AsStr $_.PNPDeviceID
    hardware_ids = $ids
  }
})

$classes = @('DISPLAY','NET','MEDIA','BLUETOOTH','SCSIADAPTER','HDC','CAMERA','BIOMETRIC')
$key_drivers = @($signed_records | Where-Object {
  $_.DeviceClass -in $classes -and $_.DeviceName
} | ForEach-Object {
  [ordered]@{
    device_class = AsStr $_.DeviceClass
    device_name  = AsStr $_.DeviceName
    manufacturer = AsStr $_.Manufacturer
    provider     = AsStr $_.DriverProviderName
    version      = AsStr $_.DriverVersion
    date         = AsDate $_.DriverDate
    hardware_id  = AsStr $_.HardWareID
  }
})

$signed = @{}
foreach ($driver in $signed_records) {
  if ($driver.DeviceID) { $signed[[string]$driver.DeviceID] = $driver }
}
$devices = @($pnp | Where-Object { $_.Present } | ForEach-Object {
  $id = AsStr $_.PNPDeviceID
  $driver = $signed[$id]
  [string[]]$hardware = if ($_.HardwareID) { @($_.HardwareID | ForEach-Object { [string]$_ }) } else { @() }
  [string[]]$compatible = if ($_.CompatibleID) { @($_.CompatibleID | ForEach-Object { [string]$_ }) } else { @() }
  $installed = if ($driver) {
    [ordered]@{
      provider     = AsStr $driver.DriverProviderName
      version      = AsStr $driver.DriverVersion
      date         = AsDate $driver.DriverDate
      inf_name     = AsStr $driver.InfName
      manufacturer = AsStr $driver.Manufacturer
    }
  } else { $null }
  [ordered]@{
    instance_id     = $id
    name            = if ($_.Name) { [string]$_.Name } else { AsStr $_.Description }
    class           = AsStr $_.PNPClass
    manufacturer    = AsStr $_.Manufacturer
    hardware_ids    = $hardware
    compatible_ids  = $compatible
    status          = AsStr $_.Status
    problem_code    = if ($null -eq $_.ConfigManagerErrorCode) { $null } else { [uint32]$_.ConfigManagerErrorCode }
    installed_driver = $installed
  }
})

[ordered]@{
  board           = $board
  cpus            = $cpus
  ram             = $ram
  disks           = $disks
  problem_devices = $problem_devices
  key_drivers     = $key_drivers
  devices         = $devices
  inventory_errors = $inventory_errors
} | ConvertTo-Json -Depth 6 -Compress
"#;

    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| format!("failed to run powershell.exe for hardware probe: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("hardware probe failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_hardware_json(&stdout)
}
