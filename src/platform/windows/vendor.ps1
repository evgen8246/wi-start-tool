$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$handler = New-Object System.Net.Http.HttpClientHandler
$handler.AllowAutoRedirect = $false
$client = [System.Net.Http.HttpClient]::new($handler)
$client.Timeout = [TimeSpan]::FromMinutes(3)
function Get-IntelResponse([uri]$uri, [string]$hostName) {
    for ($i=0; $i -le 4; $i++) {
        if ($uri.Scheme -ne 'https' -or $uri.Host -ne $hostName -or !$uri.IsDefaultPort -or $uri.UserInfo) { throw 'Unexpected origin' }
        $r = $client.GetAsync($uri,[System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
        if ([int]$r.StatusCode -eq 200) { return $r }
        try {
            if ([int]$r.StatusCode -notin 301,302,303,307,308 -or !$r.Headers.Location) { throw 'Download unavailable' }
            $uri = [uri]::new($uri,$r.Headers.Location)
        } finally { $r.Dispose() }
    }
    throw 'Too many redirects'
}
function Save-IntelPackage {
    $page = Get-IntelResponse $env:WI_PAGE 'www.intel.com'
    $page.Content.LoadIntoBufferAsync(8388608).GetAwaiter().GetResult() | Out-Null
    $html = $page.Content.ReadAsStringAsync().GetAwaiter().GetResult()
    if (!$html.Contains('AX210') -or !$html.ToUpperInvariant().Contains($env:WI_HASH) -or $html -notmatch 'https://downloadmirror\.intel\.com/924596/[a-z0-9._-]*24\.60\.0[a-z0-9._-]*\.exe["\x27]') { throw 'Package unavailable or changed' }
    $url = $Matches[0].Substring(0,$Matches[0].Length-1)
    $response = Get-IntelResponse $url 'downloadmirror.intel.com'
    $size = $response.Content.Headers.ContentLength
    if ($size -lt 1024 -or $size -gt 67108864 -or $response.Content.Headers.ContentType.MediaType -match 'html') { throw 'Unexpected content' }
    $response.Content.LoadIntoBufferAsync(67108864).GetAwaiter().GetResult() | Out-Null
    $bytes = $response.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
    if ($bytes.Length -ne $size -or $bytes[0] -ne 77 -or $bytes[1] -ne 90) { throw 'Invalid executable' }
    $file = [IO.File]::Open($env:WI_OUT,[IO.FileMode]::CreateNew)
    try { $file.Write($bytes,0,$bytes.Length) } finally { $file.Dispose() }
    $response.RequestMessage.RequestUri.AbsoluteUri
}
try { Save-IntelPackage } finally { $client.Dispose() }
