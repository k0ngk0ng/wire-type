param(
    [string]$Version = "0.1.0-dev",
    [string]$PackageRoot = $PSScriptRoot,
    [switch]$SkipCtfmon
)

$ErrorActionPreference = "Stop"

function Get-NativeRegsvr32 {
    if ($env:PROCESSOR_ARCHITEW6432) {
        return Join-Path $env:WINDIR "Sysnative\regsvr32.exe"
    }
    return Join-Path $env:WINDIR "System32\regsvr32.exe"
}

function Invoke-Regsvr32([string[]]$Arguments) {
    $Process = Start-Process -FilePath (Get-NativeRegsvr32) -ArgumentList $Arguments -Wait -PassThru
    if ($Process.ExitCode -ne 0) {
        throw "regsvr32 failed with exit code $($Process.ExitCode)"
    }
}

function Get-LowerHash([string]$Path) {
    return (Get-FileHash -Algorithm SHA256 $Path).Hash.ToLowerInvariant()
}

function Get-ExpectedPackageHash([string]$RelativePath) {
    $ChecksumPath = Join-Path $PackageRoot "SHA256SUMS.txt"
    if (!(Test-Path $ChecksumPath)) { return $null }
    $Pattern = "^([0-9a-fA-F]{64})  $([Regex]::Escape($RelativePath))$"
    $Match = Get-Content $ChecksumPath | Select-String -Pattern $Pattern | Select-Object -First 1
    if (!$Match) { throw "SHA256SUMS.txt has no entry for $RelativePath" }
    return $Match.Matches[0].Groups[1].Value.ToLowerInvariant()
}

function Write-JsonAtomically($Value, [string]$Path) {
    $Temporary = "$Path.tmp-$PID-$([Guid]::NewGuid().ToString('N'))"
    $Backup = "$Path.backup"
    try {
        $Value | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8 $Temporary
        if (Test-Path $Path) { Copy-Item $Path $Backup -Force }
        Move-Item $Temporary $Path -Force
    }
    finally {
        if (Test-Path $Temporary) { Remove-Item $Temporary -Force }
    }
}

$Architecture = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }
$SourceDirectory = Join-Path $PackageRoot $Architecture
$SourceDll = Join-Path $SourceDirectory "WireType.dll"
$SourceSettings = Join-Path $SourceDirectory "WireTypeSettings.exe"
$SourceDictionary = Join-Path $SourceDirectory "wiretype-v1.wtd"
if (!(Test-Path $SourceDll) -or !(Test-Path $SourceSettings) -or !(Test-Path $SourceDictionary)) {
    throw "WireType package for $Architecture is incomplete under $SourceDirectory"
}

$ProductRoot = Join-Path $env:LOCALAPPDATA "WireType"
$VersionsRoot = Join-Path $ProductRoot "versions"
$ManifestPath = Join-Path $ProductRoot "current.json"
$PackageHash = Get-LowerHash $SourceDll
$SettingsHash = Get-LowerHash $SourceSettings
$DictionaryHash = Get-LowerHash $SourceDictionary
foreach ($Item in @(
    @{ Relative = "$Architecture/WireType.dll"; Actual = $PackageHash },
    @{ Relative = "$Architecture/WireTypeSettings.exe"; Actual = $SettingsHash },
    @{ Relative = "$Architecture/wiretype-v1.wtd"; Actual = $DictionaryHash }
)) {
    $Expected = Get-ExpectedPackageHash $Item.Relative
    if ($Expected -and $Expected -ne $Item.Actual) {
        throw "package checksum is invalid for $($Item.Relative)"
    }
}
$InstallId = "$Version-$Architecture-$($PackageHash.Substring(0, 12))-$($SettingsHash.Substring(0, 12))"
$InstallDirectory = Join-Path $VersionsRoot $InstallId
$InstalledDll = Join-Path $InstallDirectory "WireType.dll"
$InstalledSettings = Join-Path $InstallDirectory "WireTypeSettings.exe"
$StagingDirectory = Join-Path $VersionsRoot ".$InstallId-staging-$PID"

$Previous = $null
if (Test-Path $ManifestPath) {
    $Previous = Get-Content -Raw $ManifestPath | ConvertFrom-Json
}

New-Item -ItemType Directory -Force -Path $VersionsRoot | Out-Null
$InstalledPackageIsValid = (Test-Path $InstalledDll) -and
    (Test-Path $InstalledSettings) -and
    (Test-Path (Join-Path $InstallDirectory "wiretype-v1.wtd")) -and
    ((Get-LowerHash $InstalledDll) -eq $PackageHash) -and
    ((Get-LowerHash $InstalledSettings) -eq $SettingsHash) -and
    ((Get-LowerHash (Join-Path $InstallDirectory "wiretype-v1.wtd")) -eq $DictionaryHash)
if (!$InstalledPackageIsValid) {
    New-Item -ItemType Directory -Force -Path $StagingDirectory | Out-Null
    $QuarantineDirectory = $null
    try {
        Copy-Item $SourceDll (Join-Path $StagingDirectory "WireType.dll")
        Copy-Item $SourceSettings (Join-Path $StagingDirectory "WireTypeSettings.exe")
        Copy-Item $SourceDictionary (Join-Path $StagingDirectory "wiretype-v1.wtd")
        if ((Get-LowerHash (Join-Path $StagingDirectory "WireType.dll")) -ne $PackageHash -or
            (Get-LowerHash (Join-Path $StagingDirectory "WireTypeSettings.exe")) -ne $SettingsHash -or
            (Get-LowerHash (Join-Path $StagingDirectory "wiretype-v1.wtd")) -ne $DictionaryHash) {
            throw "staged WireType package differs from its source"
        }
        if (Test-Path $InstallDirectory) {
            $QuarantineDirectory = "$InstallDirectory.corrupt-$PID-$([Guid]::NewGuid().ToString('N'))"
            Move-Item $InstallDirectory $QuarantineDirectory
        }
        try {
            Move-Item $StagingDirectory $InstallDirectory
        }
        catch {
            if ($QuarantineDirectory -and (Test-Path $QuarantineDirectory) -and !(Test-Path $InstallDirectory)) {
                Move-Item $QuarantineDirectory $InstallDirectory
            }
            throw
        }
    }
    finally {
        if (Test-Path $StagingDirectory) {
            Remove-Item -Recurse -Force $StagingDirectory
        }
    }
}

try {
    Invoke-Regsvr32 @("/s", "`"$InstalledDll`"")
}
catch {
    if ($Previous -and (Test-Path $Previous.dllPath)) {
        try { Invoke-Regsvr32 @("/s", "`"$([string]$Previous.dllPath)`"") } catch { }
    }
    throw
}

$Manifest = [ordered]@{
    schemaVersion = 1
    version = $Version
    architecture = $Architecture
    installId = $InstallId
    dllPath = $InstalledDll
    settingsPath = $InstalledSettings
    packageSha256 = $PackageHash
    settingsSha256 = $SettingsHash
    installedAtUtc = [DateTime]::UtcNow.ToString("o")
    previous = if ($Previous) { $Previous } else { $null }
}
try {
    Write-JsonAtomically $Manifest $ManifestPath
}
catch {
    if ($Previous -and (Test-Path $Previous.dllPath)) {
        try { Invoke-Regsvr32 @("/s", "`"$([string]$Previous.dllPath)`"") } catch { }
    }
    else {
        try { Invoke-Regsvr32 @("/u", "/s", "`"$InstalledDll`"") } catch { }
    }
    throw
}

$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$ShortcutPath = Join-Path $StartMenu "WireType 设置.lnk"
try {
    New-Item -ItemType Directory -Force -Path $StartMenu | Out-Null
    $Shell = New-Object -ComObject WScript.Shell
    $Shortcut = $Shell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $InstalledSettings
    $Shortcut.WorkingDirectory = $InstallDirectory
    $Shortcut.Description = "WireType 设置与用户词典"
    $Shortcut.Save()
}
catch {
    Write-Warning "WireType was installed, but the Start menu shortcut could not be created: $_"
}

$Ctfmon = Join-Path $env:WINDIR "System32\ctfmon.exe"
if (!$SkipCtfmon -and (Test-Path $Ctfmon)) {
    Start-Process $Ctfmon | Out-Null
}

Write-Host "WireType $Version installed for $Architecture."
Write-Host "Settings: $InstalledSettings"
Write-Host "If it is not visible yet, open Settings > Time & language > Language & region and add WireType."
