param(
    [string]$CertificateThumbprint,
    [string]$PfxPath,
    [securestring]$PfxPassword,
    [string]$TimestampUrl = "http://timestamp.digicert.com"
)

$ErrorActionPreference = "Stop"
$DistRoot = if (Test-Path (Join-Path $PSScriptRoot "x64")) {
    $PSScriptRoot
} else {
    (Resolve-Path (Join-Path $PSScriptRoot "..\..\..\dist\windows")).Path
}

if ([string]::IsNullOrWhiteSpace($CertificateThumbprint) -eq [string]::IsNullOrWhiteSpace($PfxPath)) {
    throw "Specify exactly one of -CertificateThumbprint or -PfxPath"
}

$SignTool = (Get-Command signtool.exe -ErrorAction SilentlyContinue).Source
if (!$SignTool) {
    $Candidates = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '\\x64\\signtool\.exe$' } |
        Sort-Object FullName -Descending
    $SignTool = $Candidates | Select-Object -First 1 -ExpandProperty FullName
}
if (!$SignTool) { throw "signtool.exe was not found; install the Windows SDK" }

$Files = @(
    (Join-Path $DistRoot "x64\WireType.dll"),
    (Join-Path $DistRoot "x64\WireTypeSettings.exe"),
    (Join-Path $DistRoot "arm64\WireType.dll"),
    (Join-Path $DistRoot "arm64\WireTypeSettings.exe")
)
foreach ($File in $Files) {
    if (!(Test-Path $File)) { throw "Missing release binary: $File" }
}

$CredentialArguments = if ($PfxPath) {
    if (!(Test-Path $PfxPath)) { throw "PFX file does not exist: $PfxPath" }
    $PlainPassword = if ($PfxPassword) {
        [System.Net.NetworkCredential]::new("", $PfxPassword).Password
    } else {
        ""
    }
    @("/f", (Resolve-Path $PfxPath).Path, "/p", $PlainPassword)
} else {
    @("/sha1", ($CertificateThumbprint -replace "\s", ""))
}

try {
    foreach ($File in $Files) {
        & $SignTool sign /fd SHA256 /td SHA256 /tr $TimestampUrl @CredentialArguments $File
        if ($LASTEXITCODE -ne 0) { throw "signtool sign failed for $File" }
        & $SignTool verify /pa /all /v $File
        if ($LASTEXITCODE -ne 0) { throw "signtool verify failed for $File" }
    }
}
finally {
    if (Get-Variable PlainPassword -ErrorAction SilentlyContinue) {
        $PlainPassword = $null
    }
}

$HashPaths = @(
    "x64/WireType.dll", "x64/WireTypeSettings.exe", "x64/wiretype-v1.wtd",
    "arm64/WireType.dll", "arm64/WireTypeSettings.exe", "arm64/wiretype-v1.wtd",
    "install.ps1", "rollback.ps1", "uninstall.ps1"
)
$HashLines = foreach ($RelativePath in $HashPaths) {
    $NativePath = Join-Path $DistRoot ($RelativePath -replace "/", "\")
    $Hash = (Get-FileHash -Algorithm SHA256 $NativePath).Hash.ToLowerInvariant()
    "$Hash  $RelativePath"
}
$HashLines | Set-Content -Encoding ascii (Join-Path $DistRoot "SHA256SUMS.txt")
Write-Host "Signed and verified WireType Windows x64 and ARM64 binaries."
