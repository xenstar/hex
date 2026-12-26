<#
.SYNOPSIS
Install the locally built Hex Enhance binary beside the official Hex.

.DESCRIPTION
This is the fork's own installer. It copies a built hex.exe as
hex-enhance.exe, creates a Hex Enhance Start Menu shortcut, and registers a
separate per-user uninstall entry. It never writes to the official Hex
installation, shortcuts, registry entries, or data folders.
#>
[CmdletBinding()]
param(
    [string]$Executable = '',

    [string]$InstallDir = $(Join-Path $env:LOCALAPPDATA 'Programs\Hex Enhance'),

    [string]$Version = '3.9.1-enhance.2'
)

if ([string]::IsNullOrWhiteSpace($Executable)) {
    $beside = Join-Path $PSScriptRoot '..\hex.exe'
    $built = Join-Path $PSScriptRoot '..\target\release\hex.exe'
    if (Test-Path -LiteralPath $beside) {
        $Executable = $beside
    } elseif (Test-Path -LiteralPath $built) {
        $Executable = $built
    } else {
        throw 'Pass -Executable with the built hex.exe, or put hex.exe next to the scripts folder.'
    }
}

$ErrorActionPreference = 'Stop'

$source = (Resolve-Path -LiteralPath $Executable).Path
$root = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
$official = [IO.Path]::GetFullPath('E:\Program Files\Hex').TrimEnd('\')
if ([string]::Equals($root, $official, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Refusing to install Hex Enhance into the official Hex folder.'
}
if ($root -eq [IO.Path]::GetPathRoot($root).TrimEnd('\') -or $root.Length -lt 3) {
    throw "Refusing unsafe install directory: $root"
}

$installedExe = Join-Path $root 'hex-enhance.exe'
New-Item -ItemType Directory -Force -Path $root | Out-Null

# Only stop our renamed process. Official Hex is named hex.exe and is left alone.
Get-Process -Name 'hex-enhance' -ErrorAction SilentlyContinue | ForEach-Object {
    $path = $_.Path
    if ($path -and [string]::Equals([IO.Path]::GetFullPath($path), $installedExe, [StringComparison]::OrdinalIgnoreCase)) {
        Stop-Process -Id $_.Id -Force
    }
}
Start-Sleep -Milliseconds 300

$next = "$installedExe.new"
Copy-Item -LiteralPath $source -Destination $next -Force
Move-Item -LiteralPath $next -Destination $installedExe -Force
Set-Content -LiteralPath (Join-Path $root 'VERSION.txt') -Value $Version -Encoding ascii

$repo = Split-Path -Parent $PSScriptRoot
foreach ($file in @('LICENSE', 'THIRD_PARTY_NOTICES.md')) {
    $from = Join-Path $repo $file
    if (Test-Path -LiteralPath $from) {
        $name = if ($file -eq 'LICENSE') { 'LICENSE.txt' } else { $file }
        Copy-Item -LiteralPath $from -Destination (Join-Path $root $name) -Force
    }
}

$uninstaller = Join-Path $root 'uninstall-hex-enhance.ps1'
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'uninstall-windows-enhance.ps1') -Destination $uninstaller -Force

$programs = [Environment]::GetFolderPath('Programs')
$shortcutPath = Join-Path $programs 'Hex Enhance.lnk'
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $installedExe
$shortcut.Arguments = 'app'
$shortcut.WorkingDirectory = $root
$shortcut.Description = 'Hex Enhance'
$shortcut.IconLocation = "$installedExe,0"
$shortcut.Save()

$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\HexEnhance'
if (Test-Path -LiteralPath $uninstallKey) {
    Remove-Item -LiteralPath $uninstallKey -Recurse -Force
}
New-Item -Path $uninstallKey -Force | Out-Null
$powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$uninstallCommand = "`"$powershell`" -NoProfile -ExecutionPolicy Bypass -File `"$uninstaller`""
$bytes = (Get-ChildItem -LiteralPath $root -File -Recurse | Measure-Object Length -Sum).Sum
$values = [ordered]@{
    DisplayName         = 'Hex Enhance'
    DisplayVersion      = $Version
    Publisher           = 'Xenstar'
    InstallLocation     = $root
    DisplayIcon         = "$installedExe,0"
    UninstallString     = $uninstallCommand
    QuietUninstallString = "$uninstallCommand -Quiet"
    URLInfoAbout        = 'https://github.com/xenstar/hex'
    NoModify            = 1
    NoRepair            = 1
    EstimatedSize       = [int][Math]::Ceiling($bytes / 1KB)
}
foreach ($name in $values.Keys) {
    New-ItemProperty -LiteralPath $uninstallKey -Name $name -Value $values[$name] -PropertyType String -Force | Out-Null
}
# These three are DWORDs in the standard Uninstall schema.
foreach ($name in @('NoModify', 'NoRepair', 'EstimatedSize')) {
    New-ItemProperty -LiteralPath $uninstallKey -Name $name -Value $values[$name] -PropertyType DWord -Force | Out-Null
}

Write-Output "Installed Hex Enhance $Version"
Write-Output "Executable: $installedExe"
Write-Output "Shortcut:   $shortcutPath"
