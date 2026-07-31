param(
    [Parameter(Mandatory = $true)]
    [string]$PackageRoot
)

$ErrorActionPreference = "Stop"
$PackageRoot = (Resolve-Path $PackageRoot).Path
$TestRoot = Join-Path ([System.IO.Path]::GetTempPath()) "wiretype-windows-transaction-$PID-$([Guid]::NewGuid().ToString('N'))"
$OldLocalAppData = $env:LOCALAPPDATA
$OldAppData = $env:APPDATA

try {
    $env:LOCALAPPDATA = Join-Path $TestRoot "LocalAppData"
    $env:APPDATA = Join-Path $TestRoot "AppData"
    New-Item -ItemType Directory -Force -Path $env:LOCALAPPDATA, $env:APPDATA | Out-Null

    & (Join-Path $PackageRoot "install.ps1") -Version "0.1.0-ci1" -PackageRoot $PackageRoot -SkipCtfmon
    $ManifestPath = Join-Path $env:LOCALAPPDATA "WireType\current.json"
    $FirstManifest = Get-Content -Raw $ManifestPath | ConvertFrom-Json
    Set-Content -Encoding ascii $FirstManifest.settingsPath "corrupt settings binary"
    & (Join-Path $PackageRoot "install.ps1") -Version "0.1.0-ci1" -PackageRoot $PackageRoot -SkipCtfmon
    $SourceSettingsHash = (Get-FileHash -Algorithm SHA256 (Join-Path $PackageRoot "x64\WireTypeSettings.exe")).Hash
    $RepairedSettingsHash = (Get-FileHash -Algorithm SHA256 $FirstManifest.settingsPath).Hash
    if ($SourceSettingsHash -ne $RepairedSettingsHash) {
        throw "repair install did not replace a damaged immutable package"
    }

    $BadPackage = Join-Path $TestRoot "bad-package"
    Copy-Item $PackageRoot $BadPackage -Recurse
    Set-Content -Encoding ascii (Join-Path $BadPackage "x64\WireType.dll") "not a COM DLL"
    $BadDllHash = (Get-FileHash -Algorithm SHA256 (Join-Path $BadPackage "x64\WireType.dll")).Hash.ToLowerInvariant()
    $ChecksumPath = Join-Path $BadPackage "SHA256SUMS.txt"
    $ChecksumLines = Get-Content $ChecksumPath | ForEach-Object {
        if ($_ -match "  x64/WireType\.dll$") { "$BadDllHash  x64/WireType.dll" } else { $_ }
    }
    $ChecksumLines | Set-Content -Encoding ascii $ChecksumPath
    $BadInstallFailed = $false
    try {
        & (Join-Path $BadPackage "install.ps1") -Version "0.1.0-bad" -PackageRoot $BadPackage -SkipCtfmon
    }
    catch {
        $BadInstallFailed = $true
    }
    $AfterFailure = Get-Content -Raw $ManifestPath | ConvertFrom-Json
    if (!$BadInstallFailed -or $AfterFailure.version -ne "0.1.0-ci1") {
        throw "failed registration did not preserve the active package"
    }

    & (Join-Path $PackageRoot "install.ps1") -Version "0.1.0-ci2" -PackageRoot $PackageRoot -SkipCtfmon

    $Manifest = Get-Content -Raw $ManifestPath | ConvertFrom-Json
    if ($Manifest.version -ne "0.1.0-ci2" -or !$Manifest.previous) {
        throw "upgrade manifest did not retain the previous immutable version"
    }

    & (Join-Path $PackageRoot "rollback.ps1")
    $RolledBack = Get-Content -Raw $ManifestPath | ConvertFrom-Json
    if ($RolledBack.version -ne "0.1.0-ci1") {
        throw "rollback did not restore the first package"
    }

    & (Join-Path $PackageRoot "uninstall.ps1") -RemoveUserData -RemoveInstalledFiles
    if (Test-Path $ManifestPath) { throw "uninstall left an active manifest" }
    Write-Host "Windows install/upgrade/rollback/uninstall transaction passed."
}
finally {
    $env:LOCALAPPDATA = $OldLocalAppData
    $env:APPDATA = $OldAppData
    if (Test-Path $TestRoot) { Remove-Item $TestRoot -Recurse -Force }
}
