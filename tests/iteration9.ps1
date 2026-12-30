# Standalone lab probe for Windows PowerShell 5.1. See docs/v1.2-iteration-9.md.
# No driver download, licence acceptance, installation or reboot.
[CmdletBinding(DefaultParameterSetName = 'Info')]
param(
    [Parameter(ParameterSetName = 'Search', Mandatory)]
    [switch]$Search,

    [Parameter(ParameterSetName = 'Cache', Mandatory)]
    [guid]$CacheUpdateId,
    [Parameter(ParameterSetName = 'Cache', Mandatory)]
    [ValidateRange(1, 2147483647)]
    [int]$Revision,

    [Parameter(ParameterSetName = 'Restore', Mandatory)]
    [switch]$RestorePoint
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

function Get-LabEnvironment {
    if ($env:OS -ne 'Windows_NT' -or $PSVersionTable.PSEdition -ne 'Desktop' -or
        $PSVersionTable.PSVersion -lt [version]'5.1' -or -not [Environment]::Is64BitProcess) {
        throw 'Run in 64-bit Windows PowerShell 5.1 on Windows 11 Pro x64 26H2.'
    }
    $version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    $restoreKey = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore'
    $info = [ordered]@{
        powershell = $PSVersionTable.PSVersion.ToString()
        edition = $version.EditionID
        release = $version.DisplayVersion
        build = $version.CurrentBuildNumber
        ubr = $version.UBR
        architecture = $env:PROCESSOR_ARCHITECTURE
        elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        services = @(Get-CimInstance Win32_Service |
            Where-Object { $_.Name -in 'wuauserv','BITS','DoSvc','CryptSvc','VSS','swprv','Winmgmt' } |
            Select-Object Name, State, StartMode)
    }
    try { $info.frequencyMinutes = (Get-Item $restoreKey).GetValue('SystemRestorePointCreationFrequency') }
    catch { $info.frequencyReadError = $_.Exception.Message }
    $info
}

function Get-DriverFields($Entry) {
    [ordered]@{
        class = $Entry.DriverClass
        hardwareId = $Entry.DriverHardwareID
        model = $Entry.DriverModel
        manufacturer = $Entry.DriverManufacturer
        provider = $Entry.DriverProvider
        date = $Entry.DriverVerDate.ToString('yyyy-MM-dd')
    }
}

function Get-UpdateRecord($Update) {
    $record = [ordered]@{
        updateId = $Update.Identity.UpdateID
        revision = $Update.Identity.RevisionNumber
        title = $Update.Title
        type = [int]$Update.Type
        hidden = $Update.IsHidden
        downloaded = $Update.IsDownloaded
        eulaAccepted = $Update.EulaAccepted
        maxBytes = $Update.MaxDownloadSize
        children = @(foreach ($child in $Update.BundledUpdates) { Get-UpdateRecord $child })
    }
    try { $record.rebootBehavior = $Update.InstallationBehavior.RebootBehavior }
    catch { $record.rebootError = $_.Exception.Message }
    try { $record.downloadContentCount = $Update.DownloadContents.Count }
    catch { $record.contentError = $_.Exception.Message }
    # A bundle may expose different interfaces on its root and its children.
    if ($record.type -eq 2) {
        try { $record.browseOnly = $Update.BrowseOnly }
        catch { $record.browseOnly = $null }
        try { $record.driver = Get-DriverFields $Update }
        catch { $record.driverError = $_.Exception.Message }
        try {
            $record.entries = @(foreach ($entry in $Update.WindowsDriverUpdateEntries) {
                Get-DriverFields $entry
            })
        } catch { $record.entriesError = $_.Exception.Message }
    }
    $record
}

function Get-CacheManifest($Update) {
    # WUA requires CopyFromCache on individual updates, not the bundle.
    if ($Update.BundledUpdates.Count -gt 0) {
        foreach ($child in $Update.BundledUpdates) { Get-CacheManifest $child }
        return
    }
    if (-not $Update.IsDownloaded) { throw 'A component is missing from the cache.' }
    $dir = Join-Path ([IO.Path]::GetTempPath()) ("wi-9-" + [guid]::NewGuid())
    $null = New-Item -ItemType Directory -Path $dir
    try {
        $null = $Update.CopyFromCache($dir, $false)
        $files = @(Get-ChildItem -LiteralPath $dir -Recurse -Force -File | Sort-Object FullName)
        if ($files.Count -eq 0) { throw 'CopyFromCache returned no files.' }
        foreach ($file in $files) {
            $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
            if ($hash -notmatch '^[0-9A-F]{64}$') { throw 'Missing SHA-256.' }
            $item = [ordered]@{
                updateId = $Update.Identity.UpdateID
                revision = $Update.Identity.RevisionNumber
                name = $file.FullName.Substring($dir.Length + 1)
                bytes = $file.Length
                sha256 = $hash
            }
            try {
                $sig = Get-AuthenticodeSignature -LiteralPath $file.FullName
                $item.signature = [string]$sig.Status
                if ($sig.SignerCertificate) { $item.signer = $sig.SignerCertificate.Subject }
            } catch { $item.signatureError = $_.Exception.Message }
            [pscustomobject]$item
        }
    } finally {
        Remove-Item -LiteralPath $dir -Recurse -Force
    }
}

function Confirm-LabAction([string]$Message) {
    if ([Console]::IsInputRedirected) { throw 'Interactive confirmation required.' }
    if ((Read-Host "$Message Type YES to continue") -cne 'YES') { throw 'Cancelled.' }
}

function Get-CachedSelection($Result) {
    $matchesById = @(foreach ($candidate in $Result.Updates) {
        if ($candidate.Identity.UpdateID -eq $CacheUpdateId.ToString() -and
            $candidate.Identity.RevisionNumber -eq $Revision) { $candidate }
    })
    if ($matchesById.Count -ne 1) { throw 'Expected exactly one matching update and revision.' }
    $selected = $matchesById[0]
    if (-not $selected.IsDownloaded -or -not $selected.EulaAccepted) {
        throw 'Requires an already cached package with an accepted licence.'
    }
    $selected
}

function Test-DriverSearch($Report) {
    $session = New-Object -ComObject Microsoft.Update.Session
    $searcher = $session.CreateUpdateSearcher()
    $searcher.ServerSelection = 2 # ssWindowsUpdate
    $searcher.Online = $true
    $Report.source = $searcher.ServerSelection
    if ($Report.source -ne 2) { throw 'Windows Update was not selected.' }
    $Report.criteria = "IsInstalled=0 and Type='Driver'"
    $result = $searcher.Search($Report.criteria)
    $Report.resultCode = [int]$result.ResultCode
    $Report.warnings = @(foreach ($warning in $result.Warnings) { $warning.Message })
    $Report.updates = @(foreach ($update in $result.Updates) { Get-UpdateRecord $update })
    if ($Report.resultCode -ne 2 -or $Report.warnings.Count -gt 0) {
        throw 'Windows Update search incomplete.'
    }
    if ($Report.mode -eq 'Search') {
        $Report.status = 'search_complete'
        return
    }

    $selected = Get-CachedSelection $result
    $Report.selected = Get-UpdateRecord $selected
    Write-Host (ConvertTo-Json $Report.selected -Depth 20)
    Confirm-LabAction 'Copy this cached update twice to temporary directories for inspection?'
    $Report.first = @(Get-CacheManifest $selected)
    $fresh = $searcher.Search($Report.criteria)
    if ($fresh.ResultCode -ne 2 -or $fresh.Warnings.Count -gt 0) {
        throw 'Windows Update repeat search incomplete.'
    }
    $current = Get-CachedSelection $fresh
    $Report.rechecked = Get-UpdateRecord $current
    if ((ConvertTo-Json $Report.selected -Depth 32) -cne (ConvertTo-Json $Report.rechecked -Depth 32)) {
        throw 'The selected update metadata changed between searches.'
    }
    $Report.second = @(Get-CacheManifest $current)
    $diff = Compare-Object $Report.first $Report.second -Property updateId,revision,name,bytes,sha256 -CaseSensitive
    if ($diff) { throw 'The two cache exports differ.' }
    $Report.status = 'cache_copies_match'
}

function Test-RestorePoint($Report) {
    if (-not $Report.environment.elevated) { throw 'Run as administrator to test System Restore.' }
    $Report.description = 'wi-9-' + [guid]::NewGuid()
    Confirm-LabAction "Create a Windows restore point $($Report.description)?"
    $root = Join-Path $env:LOCALAPPDATA 'wi-start-tool'
    $null = [IO.Directory]::CreateDirectory($root)
    $lock = [IO.FileStream]::new((Join-Path $root 'active.lock'), [IO.FileMode]::CreateNew,
        [IO.FileAccess]::Write, [IO.FileShare]::None, 4096, [IO.FileOptions]::DeleteOnClose)
    try {
        $before = @(Get-CimInstance -Namespace root/default -ClassName SystemRestore)
        $Report.previousIds = @($before | ForEach-Object { $_.SequenceNumber })
        $warnings = @()
        try {
            Checkpoint-Computer -Description $Report.description -RestorePointType DEVICE_DRIVER_INSTALL -WarningVariable warnings -WarningAction SilentlyContinue
        } catch {
            $Report.checkpointError = $_.Exception.Message
        }
        $Report.warnings = @($warnings | ForEach-Object { $_.ToString() })
        $after = @(Get-CimInstance -Namespace root/default -ClassName SystemRestore)
        $Report.currentIds = @($after | ForEach-Object { $_.SequenceNumber })
        $created = @($after | Where-Object {
            $_.Description -ceq $Report.description -and $_.SequenceNumber -gt 0 -and
                $_.SequenceNumber -notin $Report.previousIds
        })
        if ($Report.Contains('checkpointError') -or $created.Count -ne 1) {
            throw 'A new restore point for this run could not be confirmed.'
        }
        $Report.sequenceNumber = $created[0].SequenceNumber
        $Report.status = 'new_point_observed'
    } finally {
        $lock.Dispose()
    }
}

$report = [ordered]@{
    mode = $PSCmdlet.ParameterSetName
    startedUtc = [datetime]::UtcNow.ToString('o')
    status = 'blocked'
}
try {
    $report.environment = Get-LabEnvironment
    $os = $report.environment
    if ($os.edition -ne 'Professional' -or $os.release -ne '26H2' -or
        $os.architecture -ne 'AMD64' -or [int]$os.build -lt 26300) {
        throw 'Target must be Windows 11 Pro x64 26H2, build 26300 or later.'
    }
    if ($RestorePoint) {
        Test-RestorePoint $report
    } elseif ($Search -or $report.mode -eq 'Cache') {
        Test-DriverSearch $report
    } else {
        $report.status = 'environment_only'
    }
} catch {
    $report.error = $_.Exception.GetBaseException().Message
    $report.hresult = '0x{0:X8}' -f $_.Exception.GetBaseException().HResult
}
$report.finishedUtc = [datetime]::UtcNow.ToString('o')
ConvertTo-Json $report -Depth 32
if ($report.status -eq 'blocked') { exit 1 }
