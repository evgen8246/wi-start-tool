#Requires -Version 5.1
#Requires -RunAsAdministrator
[CmdletBinding(DefaultParameterSetName = 'Create')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Create')]
    [string]$Iso,
    [Parameter(Mandatory, ParameterSetName = 'Verify')]
    [switch]$Verify
)

$ErrorActionPreference = 'Stop'
$name = 'WI-Lab-26300-10251'
$marker = 'wi-start-tool iteration 9'
$baseline = 'Clean-26300.10251'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitProcess) {
    throw 'Use an elevated 64-bit Windows PowerShell session.'
}
if (-not (Get-Module -ListAvailable Hyper-V)) {
    throw 'Enable Hyper-V with its management tools and restart Windows first.'
}
Import-Module Hyper-V

if ($Verify) {
    $vm = Get-VM -Name $name
    if ($vm.Notes -ne $marker -or $vm.State -ne 'Running') {
        throw 'Start the lab VM created by this script and finish Windows setup.'
    }
    $session = New-PSSession -VMId $vm.Id -Credential (Get-Credential -Message 'Guest Windows administrator')
    try {
        $os = Invoke-Command -Session $session -ScriptBlock {
            $key = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
            [pscustomobject]@{
                Edition = $key.EditionID
                Release = $key.DisplayVersion
                Build = "$($key.CurrentBuildNumber).$($key.UBR)"
                Arch = $env:PROCESSOR_ARCHITECTURE
                Desktop = [Environment]::GetFolderPath('DesktopDirectory')
            }
        }
        $os | Select-Object Edition, Release, Build, Arch
        if ($os.Edition -ne 'Professional' -or $os.Release -ne '26H2' -or
            $os.Build -ne '26300.10251' -or $os.Arch -ne 'AMD64') {
            throw "Guest is $($os.Edition) $($os.Release) $($os.Build) $($os.Arch). Expected Pro 26H2 26300.10251 AMD64."
        }
        $probe = Join-Path $PSScriptRoot 'iteration9.ps1'
        $target = Join-Path $os.Desktop 'iteration9.ps1'
        $existing = Invoke-Command -Session $session -ArgumentList $target -ScriptBlock {
            param($path)
            if (Test-Path -LiteralPath $path) { (Get-FileHash -LiteralPath $path).Hash }
        }
        if ($existing -and $existing -ne (Get-FileHash -LiteralPath $probe).Hash) {
            throw 'A different iteration9.ps1 exists on the guest desktop.'
        }
        if (-not $existing) { Copy-Item -LiteralPath $probe -Destination $target -ToSession $session }
    } finally {
        Remove-PSSession $session
    }
    if (-not (Get-VMSnapshot -VMName $name | Where-Object Name -eq $baseline)) {
        Checkpoint-VM -VMName $name -SnapshotName $baseline
    }
    Get-VMSnapshot -VMName $name -Name $baseline
    return
}

$media = Get-Item -LiteralPath $Iso
if ($media.PSIsContainer -or $media.Extension -ne '.iso') { throw 'Select a Windows 11 x64 ISO.' }
if (Get-VM | Where-Object Name -eq $name) { throw "VM $name already exists. Use -Verify after setup." }
$disk = Join-Path (Get-VMHost).VirtualHardDiskPath "$name.vhdx"
if (Test-Path -LiteralPath $disk) { throw "Disk already exists at $disk." }
$network = Get-VMSwitch | Where-Object Id -eq 'c08cb7b8-9b3c-408e-8e30-5e16a3aeb444'
if (-not $network) { throw 'Hyper-V Default Switch is unavailable.' }

$vm = New-VM -Name $name -Generation 2 -MemoryStartupBytes 4GB -NewVHDPath $disk -NewVHDSizeBytes 80GB -SwitchName $network.Name
Set-VM -VM $vm -Notes $marker -AutomaticCheckpointsEnabled $false -ProcessorCount 2
Set-VMKeyProtector -VMName $name -NewLocalKeyProtector
Enable-VMTPM -VMName $name
$dvd = Add-VMDvdDrive -VMName $name -Path $media.FullName -PassThru
Set-VMFirmware -VMName $name -EnableSecureBoot On -SecureBootTemplate MicrosoftWindows -FirstBootDevice $dvd
Start-VM -Name $name
Start-Process vmconnect.exe -ArgumentList 'localhost', $name
