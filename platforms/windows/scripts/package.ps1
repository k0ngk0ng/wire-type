param(
    [string]$Version = "0.1.0",
    [switch]$AllowUnsigned
)

$ErrorActionPreference = "Stop"
$DistRoot = if (Test-Path (Join-Path $PSScriptRoot "x64")) {
    $PSScriptRoot
} else {
    (Resolve-Path (Join-Path $PSScriptRoot "..\..\..\dist\windows")).Path
}
$ReleaseRoot = Join-Path $DistRoot "releases"
$ArchiveName = "WireType-$Version-windows-x64-arm64.zip"
$ArchivePath = Join-Path $ReleaseRoot $ArchiveName
$StagingRoot = Join-Path ([System.IO.Path]::GetTempPath()) "wiretype-package-$PID-$([Guid]::NewGuid().ToString('N'))"
$PackageRoot = Join-Path $StagingRoot "WireType-$Version"

try {
    foreach ($Architecture in @("x64", "arm64")) {
        foreach ($Name in @("WireType.dll", "WireTypeSettings.exe", "wiretype-v1.wtd")) {
            $Path = Join-Path $DistRoot "$Architecture\$Name"
            if (!(Test-Path $Path)) { throw "Missing package file: $Path" }
        }
        if (!$AllowUnsigned) {
            foreach ($Name in @("WireType.dll", "WireTypeSettings.exe")) {
                $Signature = Get-AuthenticodeSignature (Join-Path $DistRoot "$Architecture\$Name")
                if ($Signature.Status -ne "Valid") {
                    throw "$Architecture\$Name does not have a valid Authenticode signature"
                }
            }
        }
    }
    foreach ($Name in @("install.ps1", "rollback.ps1", "uninstall.ps1", "SHA256SUMS.txt")) {
        if (!(Test-Path (Join-Path $DistRoot $Name))) { throw "Missing package file: $Name" }
    }

    New-Item -ItemType Directory -Force -Path $PackageRoot, $ReleaseRoot | Out-Null
    Copy-Item (Join-Path $DistRoot "x64") $PackageRoot -Recurse
    Copy-Item (Join-Path $DistRoot "arm64") $PackageRoot -Recurse
    Copy-Item (Join-Path $DistRoot "install.ps1") $PackageRoot
    Copy-Item (Join-Path $DistRoot "rollback.ps1") $PackageRoot
    Copy-Item (Join-Path $DistRoot "uninstall.ps1") $PackageRoot
    Copy-Item (Join-Path $DistRoot "SHA256SUMS.txt") $PackageRoot
    if (Test-Path $ArchivePath) { Remove-Item $ArchivePath -Force }
    Compress-Archive -Path $PackageRoot -DestinationPath $ArchivePath -CompressionLevel Optimal
    $ArchiveHash = (Get-FileHash -Algorithm SHA256 $ArchivePath).Hash.ToLowerInvariant()
    "$ArchiveHash  $ArchiveName" | Set-Content -Encoding ascii (Join-Path $ReleaseRoot "SHA256SUMS.txt")
    Write-Host $ArchivePath
}
finally {
    if (Test-Path $StagingRoot) { Remove-Item $StagingRoot -Recurse -Force }
}
