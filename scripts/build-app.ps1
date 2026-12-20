<#
.SYNOPSIS
    Builds and packs a standalone Artan OS Ring 3 application directory into a
    single-file CRC32-verified *.artapp package.

.EXAMPLE
    .\scripts\build-app.ps1 apps\artan_calculator
    .\scripts\build-app.ps1 apps\artan_calculator -Release -Installer -OutDir build\apps
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$AppDir,
    [switch]$Release,
    [switch]$Installer,
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
$FullAppDir = if ([System.IO.Path]::IsPathRooted($AppDir)) { $AppDir } else { Join-Path $RootDir $AppDir }
$ManifestPath = Join-Path $FullAppDir "app.manifest"
if (-not (Test-Path $ManifestPath)) {
    throw "app.manifest not found in $FullAppDir"
}

$CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if ((Test-Path $CargoBin) -and ($env:Path -notlike "*$CargoBin*")) {
    $env:Path = "$CargoBin;$env:Path"
}

$ProfileDir = if ($Release) { "release" } else { "debug" }
$TargetDir = Join-Path $RootDir "target\user"

Write-Host "[Artan SDK] Compiling $AppDir ($ProfileDir)..." -ForegroundColor Cyan
Push-Location $FullAppDir
try {
    $argsList = @("build", "--target", "x86_64-unknown-none", "--target-dir", $TargetDir)
    if ($Release) { $argsList += "--release" }
    & cargo @argsList
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed for $AppDir" }
} finally {
    Pop-Location
}

# Parse `entry=` and `icon=` from app.manifest
$entryBin = ""
$iconRel = ""
foreach ($line in (Get-Content $ManifestPath)) {
    $t = $line.Trim()
    if ($t -like "entry=*") { $entryBin = $t.Substring(6).Trim() }
    if ($t -like "icon=*")  { $iconRel  = $t.Substring(5).Trim() }
}
if ($entryBin -eq "") { throw "Missing 'entry=' key in $ManifestPath" }

$ElfPath = Join-Path $TargetDir "x86_64-unknown-none\$ProfileDir\$entryBin"
if (-not (Test-Path $ElfPath)) { throw "Compiled ELF binary not found at $ElfPath" }

$IconPath = if ($iconRel -ne "") { Join-Path $FullAppDir $iconRel } else { "" }
$LocalesDir = Join-Path $FullAppDir "locales"
if (-not (Test-Path $LocalesDir)) { $LocalesDir = "" }
if ($OutDir -eq "") { $OutDir = Join-Path $RootDir "build\apps" }
$OutFile = Join-Path $OutDir "$entryBin.artapp"

$apPath = Join-Path $PSScriptRoot "dotnet\ArtAppPacker.cs"
$apHash = (Get-FileHash -Path $apPath -Algorithm SHA256).Hash.Substring(0, 8)
$PackerTypeName = "ArtAppPacker_$apHash"
if (-not ($PackerTypeName -as [type])) {
    $apSrc = [System.IO.File]::ReadAllText($apPath) -replace "public static class ArtAppPacker\b", "public static class $PackerTypeName"
    Add-Type -ReferencedAssemblies System.Numerics -TypeDefinition $apSrc
}
$PackerType = $PackerTypeName -as [type]

$bytes = $PackerType::Pack($ManifestPath, $ElfPath, $IconPath, $LocalesDir, $OutFile)
$locTag = if ($LocalesDir -ne "") { " [+locales]" } else { "" }
Write-Host "[Artan SDK] Packed $OutFile ($bytes B)$locTag" -ForegroundColor Green

if ($Installer) {
    $SetupFile = Join-Path $OutDir "$entryBin-setup.artapp"
    $setupBytes = $PackerType::PackInstaller($ManifestPath, $OutFile, $IconPath, $SetupFile)
    Write-Host "[Artan SDK] Packed Setup Installer $SetupFile ($setupBytes B)" -ForegroundColor Cyan
}
