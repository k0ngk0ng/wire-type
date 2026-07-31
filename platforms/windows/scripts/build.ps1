param(
    [ValidateSet("x64", "arm64")]
    [string]$Architecture = $(if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" })
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$Target = if ($Architecture -eq "arm64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
$DistRoot = Join-Path $RepoRoot "dist\windows"
$DistDirectory = Join-Path $DistRoot $Architecture
$DictionaryPath = Join-Path $RepoRoot "data\wiretype-v1.wtd"

if (-not (Test-Path $DictionaryPath)) {
    throw "Missing generated data/wiretype-v1.wtd. Generate it before building (make runtime-dictionary)."
}

Push-Location $RepoRoot
try {
    & cargo build --release --target $Target -p wiretype-windows -p wiretype-windows-settings
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

    New-Item -ItemType Directory -Force -Path $DistDirectory | Out-Null
    Copy-Item "target\$Target\release\wiretype_windows.dll" (Join-Path $DistDirectory "WireType.dll") -Force
    Copy-Item "target\$Target\release\WireTypeSettings.exe" (Join-Path $DistDirectory "WireTypeSettings.exe") -Force
    Copy-Item "data\wiretype-v1.wtd" (Join-Path $DistDirectory "wiretype-v1.wtd") -Force
    Copy-Item "$PSScriptRoot\install.ps1" (Join-Path $DistRoot "install.ps1") -Force
    Copy-Item "$PSScriptRoot\uninstall.ps1" (Join-Path $DistRoot "uninstall.ps1") -Force
    Copy-Item "$PSScriptRoot\rollback.ps1" (Join-Path $DistRoot "rollback.ps1") -Force
    Copy-Item "$PSScriptRoot\sign.ps1" (Join-Path $DistRoot "sign.ps1") -Force
    Copy-Item "$PSScriptRoot\package.ps1" (Join-Path $DistRoot "package.ps1") -Force

    Get-FileHash (Join-Path $DistDirectory "WireType.dll"), (Join-Path $DistDirectory "WireTypeSettings.exe"), (Join-Path $DistDirectory "wiretype-v1.wtd") |
        ConvertTo-Json -Depth 3 |
        Set-Content -Encoding utf8 (Join-Path $DistDirectory "SHA256.json")
    $RelativePaths = @(
        "x64/WireType.dll", "x64/WireTypeSettings.exe", "x64/wiretype-v1.wtd",
        "arm64/WireType.dll", "arm64/WireTypeSettings.exe", "arm64/wiretype-v1.wtd",
        "install.ps1", "rollback.ps1", "uninstall.ps1"
    )
    $HashLines = foreach ($RelativePath in $RelativePaths) {
        $NativePath = Join-Path $DistRoot ($RelativePath -replace "/", "\")
        if (Test-Path $NativePath) {
            $Hash = (Get-FileHash -Algorithm SHA256 $NativePath).Hash.ToLowerInvariant()
            "$Hash  $RelativePath"
        }
    }
    $HashLines | Set-Content -Encoding ascii (Join-Path $DistRoot "SHA256SUMS.txt")
    Write-Host "WireType Windows package: $DistDirectory"
}
finally {
    Pop-Location
}
