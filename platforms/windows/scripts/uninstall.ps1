param(
    [switch]$RemoveUserData,
    [switch]$RemoveInstalledFiles
)

$ErrorActionPreference = "Stop"
$ProductRoot = Join-Path $env:LOCALAPPDATA "WireType"
$ManifestPath = Join-Path $ProductRoot "current.json"
$ShortcutPath = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\WireType 设置.lnk"

if (Test-Path $ManifestPath) {
    $Current = Get-Content -Raw $ManifestPath | ConvertFrom-Json
    if (Test-Path $Current.dllPath) {
        $Regsvr32 = if ($env:PROCESSOR_ARCHITEW6432) {
            Join-Path $env:WINDIR "Sysnative\regsvr32.exe"
        } else {
            Join-Path $env:WINDIR "System32\regsvr32.exe"
        }
        $CurrentDll = [string]$Current.dllPath
        $Process = Start-Process -FilePath $Regsvr32 -ArgumentList @("/u", "/s", "`"$CurrentDll`"") -Wait -PassThru
        if ($Process.ExitCode -ne 0) { throw "WireType unregistration failed with exit code $($Process.ExitCode)" }
    }
    Remove-Item $ManifestPath -Force
}
$ManifestBackup = "$ManifestPath.backup"
if (Test-Path $ManifestBackup) { Remove-Item $ManifestBackup -Force }

if (Test-Path $ShortcutPath) {
    Remove-Item $ShortcutPath -Force
}

if ($RemoveInstalledFiles) {
    $VersionsRoot = Join-Path $ProductRoot "versions"
    if (Test-Path $VersionsRoot) {
        Remove-Item -Recurse -Force $VersionsRoot
    }
}

if ($RemoveUserData) {
    $UserDatabase = Join-Path $ProductRoot "user-v1.sqlite3"
    foreach ($Path in @($UserDatabase, "$UserDatabase-shm", "$UserDatabase-wal")) {
        if (Test-Path $Path) { Remove-Item -Force $Path }
    }
    foreach ($Path in @(
        (Join-Path $ProductRoot "settings.json"),
        (Join-Path $ProductRoot "settings.json.backup")
    )) {
        if (Test-Path $Path) { Remove-Item -Force $Path }
    }
    $Logs = Join-Path $ProductRoot "logs"
    if (Test-Path $Logs) { Remove-Item -Recurse -Force $Logs }
}

Write-Host "WireType has been unregistered. Personal data was preserved unless -RemoveUserData was specified."
