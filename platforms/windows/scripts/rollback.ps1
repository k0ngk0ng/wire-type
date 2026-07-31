param()

$ErrorActionPreference = "Stop"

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
$ProductRoot = Join-Path $env:LOCALAPPDATA "WireType"
$ManifestPath = Join-Path $ProductRoot "current.json"
if (!(Test-Path $ManifestPath)) { throw "WireType is not installed" }

$Current = Get-Content -Raw $ManifestPath | ConvertFrom-Json
if (!$Current.previous -or !(Test-Path $Current.previous.dllPath)) {
    throw "No previous WireType installation is available for rollback"
}

$Regsvr32 = if ($env:PROCESSOR_ARCHITEW6432) {
    Join-Path $env:WINDIR "Sysnative\regsvr32.exe"
} else {
    Join-Path $env:WINDIR "System32\regsvr32.exe"
}
$PreviousDll = [string]$Current.previous.dllPath
$Process = Start-Process -FilePath $Regsvr32 -ArgumentList @("/s", "`"$PreviousDll`"") -Wait -PassThru
if ($Process.ExitCode -ne 0) { throw "rollback registration failed with exit code $($Process.ExitCode)" }

try {
    Write-JsonAtomically $Current.previous $ManifestPath
}
catch {
    try {
        $CurrentDll = [string]$Current.dllPath
        $Restore = Start-Process -FilePath $Regsvr32 -ArgumentList @("/s", "`"$CurrentDll`"") -Wait -PassThru
        if ($Restore.ExitCode -ne 0) { Write-Warning "Could not restore current registration" }
    }
    catch { Write-Warning "Could not restore current registration: $_" }
    throw
}
$ShortcutPath = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\WireType 设置.lnk"
if ($Current.previous.settingsPath -and (Test-Path $Current.previous.settingsPath)) {
    try {
        $Shell = New-Object -ComObject WScript.Shell
        $Shortcut = $Shell.CreateShortcut($ShortcutPath)
        $Shortcut.TargetPath = [string]$Current.previous.settingsPath
        $Shortcut.WorkingDirectory = Split-Path -Parent ([string]$Current.previous.settingsPath)
        $Shortcut.Description = "WireType 设置与用户词典"
        $Shortcut.Save()
    }
    catch {
        Write-Warning "Rollback succeeded, but the Start menu shortcut could not be updated: $_"
    }
}
Write-Host "WireType rolled back to $($Current.previous.version)."
