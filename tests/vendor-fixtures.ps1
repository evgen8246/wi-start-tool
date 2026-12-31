$ErrorActionPreference = 'Stop'
$source = Get-Content -Raw -LiteralPath "$PSScriptRoot/../src/platform/windows/vendor.ps1"
$ast = [scriptblock]::Create($source).Ast
Add-Type -AssemblyName System.Net.Http
foreach ($statement in $ast.EndBlock.Statements) {
    if ($statement -is [System.Management.Automation.Language.FunctionDefinitionAst]) {
        . ([scriptblock]::Create($statement.Extent.Text))
    }
}
function Assert-Rejected([scriptblock]$action, [string]$message) {
    try { & $action } catch {
        if ($_.Exception.Message -like "*$message*") { return }
        throw
    }
    throw "Accepted unsafe input: $message"
}
Assert-Rejected { Get-IntelResponse 'https://downloadmirror.intel.com.example.org/a.exe' 'downloadmirror.intel.com' } 'Unexpected origin'
Assert-Rejected { Get-IntelResponse 'http://downloadmirror.intel.com/a.exe' 'downloadmirror.intel.com' } 'Unexpected origin'
class RedirectFixture {
    [int] $Requests
    [object] GetAsync([uri]$uri, [object]$options) {
        $this.Requests++
        $response = [System.Net.Http.HttpResponseMessage]::new([System.Net.HttpStatusCode]::Found)
        $response.Headers.Location = [uri]'https://example.invalid/driver.exe'
        $task = [System.Threading.Tasks.TaskCompletionSource[System.Net.Http.HttpResponseMessage]]::new()
        $task.SetResult($response)
        return $task.Task
    }
}
$client = [RedirectFixture]::new()
Assert-Rejected { Get-IntelResponse 'https://downloadmirror.intel.com/a.exe' 'downloadmirror.intel.com' } 'Unexpected origin'
if ($client.Requests -ne 1) { throw 'Off-origin redirect was followed' }

$env:WI_PAGE = 'https://www.intel.com/test'
$env:WI_HASH = 'A' * 64
$env:WI_OUT = Join-Path $env:TEMP ([guid]::NewGuid().ToString()+'.exe')
function Get-IntelResponse([uri]$uri, [string]$hostName) {
    if ($scenario -eq 'network') { throw 'Offline' }
    $r = [System.Net.Http.HttpResponseMessage]::new()
    $r.RequestMessage = [System.Net.Http.HttpRequestMessage]::new([System.Net.Http.HttpMethod]::Get,$uri)
    if ($hostName -eq 'www.intel.com') {
        $text = "AX210 $env:WI_HASH https://downloadmirror.intel.com/924596/WiFi-24.60.0.exe`""
        if ($scenario -eq 'captcha') { $text = 'CAPTCHA' }
        $r.Content = [System.Net.Http.StringContent]::new($text)
    } else {
        $bytes = [byte[]]::new(2048)
        $bytes[0]=77
        $bytes[1]=90
        $r.Content = [System.Net.Http.ByteArrayContent]::new($bytes)
        if ($scenario -eq 'html') { $r.Content.Headers.ContentType = [System.Net.Http.Headers.MediaTypeHeaderValue]::new('text/html') }
        if ($scenario -eq 'partial') { $r.Content.Headers.ContentLength = 4096 }
    }
    return $r
}
try {
    $scenario='network'
    Assert-Rejected { Save-IntelPackage } 'Offline'
    $scenario='captcha'
    Assert-Rejected { Save-IntelPackage } 'Package unavailable'
    $scenario='html'
    Assert-Rejected { Save-IntelPackage } 'Unexpected content'
    $scenario='partial'
    Assert-Rejected { Save-IntelPackage } 'Invalid executable'
    $scenario='valid'
    Save-IntelPackage
    if ((Get-Item -LiteralPath $env:WI_OUT).Length -ne 2048) { throw 'Missing fixture' }
} finally { Remove-Item -LiteralPath $env:WI_OUT -ErrorAction SilentlyContinue }
