function Get-InfDriverVersion([string]$path) {
    $inVersion = $false
    $versions = @()
    foreach ($line in [IO.File]::ReadAllLines($path)) {
        $text = ($line -split ';', 2)[0].Trim()
        if ($text -match '^\[(.+)\]$') { $inVersion = $Matches[1] -ieq 'Version'; continue }
        if ($inVersion -and $text -match '^DriverVer\s*=\s*\d{1,2}/\d{1,2}/\d{4}\s*,\s*(\d+\.\d+\.\d+\.\d+)\s*$') {
            $versions += $Matches[1]
        }
    }
    if ($versions.Count -eq 1) { return $versions[0] }
    return $null
}

function Assert-DriverCatalog([string]$directory, [System.IO.FileInfo[]]$files) {
    if (-not ('WiCatalogMember' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Runtime.InteropServices;

public static class WiCatalogMember {
    [StructLayout(LayoutKind.Sequential)]
    struct Blob { public uint Size; public IntPtr Data; }
    [StructLayout(LayoutKind.Sequential)]
    struct Attribute { public IntPtr Oid; public Blob Value; }
    [StructLayout(LayoutKind.Sequential)]
    struct Algorithm { public IntPtr Oid; public Blob Parameters; }
    [StructLayout(LayoutKind.Sequential)]
    struct Indirect { public Attribute Data; public Algorithm Algorithm; public Blob Digest; }
    [StructLayout(LayoutKind.Sequential)]
    struct Member {
        public uint Size; public IntPtr Tag, FileName; public Guid Subject;
        public uint Flags; public IntPtr IndirectData;
    }
    [DllImport("wintrust.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CryptCATAdminAcquireContext2(out IntPtr admin, IntPtr subsystem,
        string algorithm, IntPtr policy, uint flags);
    [DllImport("wintrust.dll", SetLastError=true)]
    static extern bool CryptCATAdminCalcHashFromFileHandle2(IntPtr admin, IntPtr file,
        ref uint size, byte[] hash, uint flags);
    [DllImport("wintrust.dll", SetLastError=true)]
    static extern bool CryptCATAdminReleaseContext(IntPtr admin, uint flags);
    [DllImport("wintrust.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CryptCATOpen(string file, uint flags, IntPtr provider, uint version, uint encoding);
    [DllImport("wintrust.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CryptCATGetMemberInfo(IntPtr catalog, string tag);
    [DllImport("wintrust.dll", SetLastError=true)]
    static extern bool CryptCATClose(IntPtr catalog);

    public static bool Contains(string catalog, string file, string algorithm) {
        IntPtr admin = IntPtr.Zero, cat = IntPtr.Zero;
        if (!CryptCATAdminAcquireContext2(out admin, IntPtr.Zero, algorithm, IntPtr.Zero, 0))
            throw new InvalidOperationException("Cannot acquire catalog hash context");
        try {
            cat = CryptCATOpen(catalog, 0, IntPtr.Zero, 0, 0);
            if (cat == new IntPtr(-1) || cat == IntPtr.Zero)
                throw new InvalidOperationException("Cannot open driver catalog");
            using (var stream = File.OpenRead(file)) {
                uint size = 0;
                IntPtr handle = stream.SafeFileHandle.DangerousGetHandle();
                if (!CryptCATAdminCalcHashFromFileHandle2(admin, handle, ref size, null, 0) || size == 0)
                    throw new InvalidOperationException("Cannot determine catalog hash size");
                byte[] hash = new byte[size];
                if (!CryptCATAdminCalcHashFromFileHandle2(admin, handle, ref size, hash, 0))
                    throw new InvalidOperationException("Cannot calculate catalog hash");
                string tag = BitConverter.ToString(hash, 0, (int)size).Replace("-", "");
                IntPtr member = CryptCATGetMemberInfo(cat, tag);
                if (member == IntPtr.Zero) return false;
                var info = (Member)Marshal.PtrToStructure(member, typeof(Member));
                if (info.IndirectData == IntPtr.Zero) return false;
                var indirect = (Indirect)Marshal.PtrToStructure(info.IndirectData, typeof(Indirect));
                string oid = Marshal.PtrToStringAnsi(indirect.Algorithm.Oid);
                string expected = algorithm == "SHA256" ? "2.16.840.1.101.3.4.2.1" : "1.3.14.3.2.26";
                if (oid != expected || indirect.Digest.Size != size || indirect.Digest.Data == IntPtr.Zero)
                    return false;
                byte[] digest = new byte[size];
                Marshal.Copy(indirect.Digest.Data, digest, 0, (int)size);
                for (int i = 0; i < size; i++) if (digest[i] != hash[i]) return false;
                return true;
            }
        } finally {
            if (cat != IntPtr.Zero && cat != new IntPtr(-1)) CryptCATClose(cat);
            CryptCATAdminReleaseContext(admin, 0);
        }
    }
}
'@
    }
    $infs = @($files | Where-Object Extension -ieq '.inf')
    $cats = @($files | Where-Object Extension -ieq '.cat')
    if ($infs.Count -eq 0 -or $cats.Count -eq 0) { throw 'Driver export lacks INF or catalog' }
    $used = @{}
    foreach ($inf in $infs) {
        $inVersion = $false
        $directives = @{}
        foreach ($line in [IO.File]::ReadAllLines($inf.FullName)) {
            $text = ($line -split ';', 2)[0].Trim()
            if ($text -match '^\[(.+)\]$') { $inVersion = $Matches[1] -ieq 'Version'; continue }
            if ($inVersion -and $text -match '^CatalogFile(?:\.(NTamd64|NT|))?\s*=\s*"?([^"]+?)"?\s*$') {
                $directives[[string]$Matches[1]] = $Matches[2].Trim()
            }
        }
        $name = $null
        foreach ($key in @('NTamd64','NT','')) {
            if ($directives.ContainsKey($key)) { $name = $directives[$key]; break }
        }
        if (!$name -or [IO.Path]::GetFileName($name) -cne $name -or [IO.Path]::GetExtension($name) -ine '.cat') {
            throw ('Invalid catalog reference in ' + $inf.Name)
        }
        $matching = @($cats | Where-Object { $_.DirectoryName -ieq $inf.DirectoryName -and $_.Name -ieq $name })
        if ($matching.Count -ne 1) { throw ('Missing or ambiguous catalog for ' + $inf.Name) }
        $cat = $matching[0]
        if ([string](Get-AuthenticodeSignature -LiteralPath $cat.FullName).Status -ne 'Valid') {
            throw ('Untrusted driver catalog: ' + $cat.Name)
        }
        if (-not ([WiCatalogMember]::Contains($cat.FullName, $inf.FullName, 'SHA256') -or
                  [WiCatalogMember]::Contains($cat.FullName, $inf.FullName, 'SHA1'))) {
            throw ('INF is absent from its catalog: ' + $inf.Name)
        }
        $used[$cat.FullName] = $cat
    }
    foreach ($cat in $cats) {
        if (!$used.ContainsKey($cat.FullName)) { throw ('Unreferenced catalog: ' + $cat.Name) }
    }
    foreach ($file in $files) {
        if ($file.Extension -ieq '.cat' -or $file.Extension -ieq '.inf') { continue }
        $found = $false
        foreach ($cat in $used.Values) {
            if ([WiCatalogMember]::Contains($cat.FullName, $file.FullName, 'SHA256') -or
                [WiCatalogMember]::Contains($cat.FullName, $file.FullName, 'SHA1')) { $found = $true; break }
        }
        if (!$found) { throw ('File is absent from trusted driver catalogs: ' + $file.Name) }
    }
}
