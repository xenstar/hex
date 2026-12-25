<#
.SYNOPSIS
Remove the Hex Enhance program without touching official Hex.

.DESCRIPTION
Keeps Hex Enhance settings, history, and models unless -DeleteData is given.
#>
[CmdletBinding()]
param(
    [switch]$Quiet,
    [switch]$DeleteData
)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
$installedExe = Join-Path $root 'hex-enhance.exe'
$official = [IO.Path]::GetFullPath('E:\Program Files\Hex').TrimEnd('\')
$parent = Split-Path -Parent $root

if ($root -eq [IO.Path]::GetPathRoot($root).TrimEnd('\') -or $root.Length -lt 3) {
    throw "Refusing unsafe uninstall directory: $root"
}
if ([string]::Equals($root, $official, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Refusing to uninstall the official Hex folder.'
}

# The installer always writes VERSION.txt and hex-enhance.exe. Refuse a source
# checkout (or a copied script elsewhere) so cleanup can never remove the repo.
$hasInstalledArtifact =
    (Test-Path -LiteralPath (Join-Path $root 'VERSION.txt')) -or
    (Test-Path -LiteralPath $installedExe)
$looksLikeCheckout =
    (Test-Path -LiteralPath (Join-Path $root 'Cargo.toml')) -or
    (Test-Path -LiteralPath (Join-Path $parent 'Cargo.toml'))
if (-not $hasInstalledArtifact -or $looksLikeCheckout) {
    throw "Refusing to uninstall: '$root' does not look like a Hex Enhance installation. Run the copy installed with Hex Enhance."
}

# Only stop the renamed fork executable from this install folder.
Get-Process -Name 'hex-enhance' -ErrorAction SilentlyContinue | ForEach-Object {
    $path = $_.Path
    if ($path -and [string]::Equals([IO.Path]::GetFullPath($path), $installedExe, [StringComparison]::OrdinalIgnoreCase)) {
        Stop-Process -Id $_.Id -Force
    }
}
Start-Sleep -Milliseconds 300

$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Hex Enhance.lnk'
if (Test-Path -LiteralPath $shortcut) {
    Remove-Item -LiteralPath $shortcut -Force
}

$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (Test-Path -LiteralPath $runKey) {
    $run = Get-ItemProperty -LiteralPath $runKey -ErrorAction SilentlyContinue
    if ($run -and $run.PSObject.Properties.Name -contains 'Hex Enhance') {
        $command = [string]$run.'Hex Enhance'
        if ($command.IndexOf($installedExe, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Remove-ItemProperty -LiteralPath $runKey -Name 'Hex Enhance' -ErrorAction SilentlyContinue
        }
    }
}

$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\HexEnhance'
if (Test-Path -LiteralPath $uninstallKey) {
    Remove-Item -LiteralPath $uninstallKey -Recurse -Force
}

if ($DeleteData) {
    $data = @(
        (Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'hex-enhance'),
        (Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'hex-enhance'),
        (Join-Path $env:USERPROFILE '.config\hex-enhance')
    )
    foreach ($folder in $data) {
        if (Test-Path -LiteralPath $folder) {
            Remove-Item -LiteralPath $folder -Recurse -Force
        }
    }
}

Get-ChildItem -LiteralPath $root -File -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -ne 'uninstall-hex-enhance.ps1' } |
    ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }

# The script file itself is removable after Windows PowerShell has parsed it.
if (-not $Quiet) {
    Write-Output 'Hex Enhance was removed. Settings and models were kept unless -DeleteData was used.'
}
Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
