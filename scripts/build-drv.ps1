<#
.SYNOPSIS
    Builds and packs a standalone Artan OS Ring 3 driver crate into a single-file
    CRC32 + Ed25519 signed *.artdrv v1 package.

.EXAMPLE
    .\scripts\build-drv.ps1 drivers\artan_drv_telemetry -Release -System
    .\scripts\build-drv.ps1 drivers\artan_drv_vgpu_probe -Release -ThirdParty -OutDir build\drivers
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$DrvDir,
    [switch]$Release,
    [switch]$System,
    [switch]$ThirdParty,
    [string]$Firmware = "",
    [string]$Config = "",
    [string]$Key = "",
    [switch]$Unsigned,
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
$FullDrvDir = if ([System.IO.Path]::IsPathRooted($DrvDir)) { $DrvDir } else { Join-Path $RootDir $DrvDir }
$ManifestPath = Join-Path $FullDrvDir "driver.manifest"
if (-not (Test-Path $ManifestPath)) {
    throw "driver.manifest not found in $FullDrvDir"
}

$CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if ((Test-Path $CargoBin) -and ($env:Path -notlike "*$CargoBin*")) {
    $env:Path = "$CargoBin;$env:Path"
}

$ProfileDir = if ($Release) { "release" } else { "debug" }
$TargetDir = Join-Path $RootDir "target\user"

Write-Host "[Artan Driver SDK] Compiling $DrvDir ($ProfileDir)..." -ForegroundColor Cyan
Push-Location $FullDrvDir
try {
    $argsList = @("build", "--target", "x86_64-unknown-none", "--target-dir", $TargetDir)
    if ($Release) { $argsList += "--release" }
    & cargo @argsList
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed for $DrvDir" }
} finally {
    Pop-Location
}

$drvId = ""
$entryBin = ""
$manifestFw = ""
$manifestCfg = ""
foreach ($line in (Get-Content $ManifestPath)) {
    $t = $line.Trim()
    if ($t -like "id=*")       { $drvId       = $t.Substring(3).Trim() }
    if ($t -like "entry=*")    { $entryBin    = $t.Substring(6).Trim() }
    if ($t -like "firmware=*") { $manifestFw  = $t.Substring(9).Trim() }
    if ($t -like "config=*")   { $manifestCfg = $t.Substring(7).Trim() }
}

if ($entryBin -eq "") {
    $cargoToml = Join-Path $FullDrvDir "Cargo.toml"
    if (Test-Path $cargoToml) {
        $tomlText = [System.IO.File]::ReadAllText($cargoToml)
        $mBin = [regex]::Match($tomlText, '(?ms)\[\[bin\]\].*?^\s*name\s*=\s*"([^"]+)"')
        if ($mBin.Success) {
            $entryBin = $mBin.Groups[1].Value.Trim()
        } else {
            $mPkg = [regex]::Match($tomlText, '(?ms)\[package\].*?^\s*name\s*=\s*"([^"]+)"')
            if ($mPkg.Success) { $entryBin = $mPkg.Groups[1].Value.Trim() }
        }
    }
}
if ($entryBin -eq "") { throw "Could not detect binary name from driver.manifest or Cargo.toml in $FullDrvDir" }

$ElfPath = Join-Path $TargetDir "x86_64-unknown-none\$ProfileDir\$entryBin"
if (-not (Test-Path $ElfPath)) { throw "Compiled driver ELF64 binary not found at $ElfPath" }

$FwPath = ""
if ($Firmware -ne "") {
    if ([System.IO.Path]::IsPathRooted($Firmware)) { $FwPath = $Firmware }
    elseif (Test-Path (Join-Path $FullDrvDir $Firmware)) { $FwPath = Join-Path $FullDrvDir $Firmware }
    else { $FwPath = Join-Path $RootDir $Firmware }
    if (-not (Test-Path $FwPath)) { throw "Firmware blob not found: $FwPath" }
} elseif ($manifestFw -ne "") {
    $FwPath = Join-Path $FullDrvDir $manifestFw
    if (-not (Test-Path $FwPath)) { throw "Firmware blob not found: $FwPath" }
} else {
    $assetsDir = Join-Path $FullDrvDir "assets"
    if (Test-Path $assetsDir) {
        $fwCands = @(Get-ChildItem -Path $assetsDir -File -Filter "*.fw")
        if ($fwCands.Count -eq 1) { $FwPath = $fwCands[0].FullName }
    }
}

$CfgPath = ""
if ($Config -ne "") {
    if ([System.IO.Path]::IsPathRooted($Config)) { $CfgPath = $Config }
    elseif (Test-Path (Join-Path $FullDrvDir $Config)) { $CfgPath = Join-Path $FullDrvDir $Config }
    else { $CfgPath = Join-Path $RootDir $Config }
    if (-not (Test-Path $CfgPath)) { throw "Config blob not found: $CfgPath" }
} elseif ($manifestCfg -ne "") {
    $CfgPath = Join-Path $FullDrvDir $manifestCfg
} elseif (Test-Path (Join-Path $FullDrvDir "config.cfg")) {
    $CfgPath = Join-Path $FullDrvDir "config.cfg"
}

if ($System -and $ThirdParty) { throw "Cannot pass both -System and -ThirdParty." }
$IsSystem = if ($System) { $true } elseif ($ThirdParty) { $false } else { $drvId.ToLowerInvariant().StartsWith("artan.") }

if ($OutDir -eq "") { $OutDir = Join-Path $RootDir "build\drivers" }
elseif (-not [System.IO.Path]::IsPathRooted($OutDir)) { $OutDir = Join-Path $RootDir $OutDir }
$OutFile = Join-Path $OutDir "$entryBin.artdrv"

$dpPath = Join-Path $PSScriptRoot "dotnet\ArtDrvPacker.cs"
$dpHash = (Get-FileHash -Path $dpPath -Algorithm SHA256).Hash.Substring(0, 8)
$DrvPackerTypeName = "ArtDrvPacker_$dpHash"
if (-not ($DrvPackerTypeName -as [type])) {
    $dpSrc = [System.IO.File]::ReadAllText($dpPath) -replace "public static class ArtDrvPacker\b", "public static class $DrvPackerTypeName"
    Add-Type -ReferencedAssemblies System.Numerics -TypeDefinition $dpSrc
}
$DrvPackerType = $DrvPackerTypeName -as [type]

$bytes = $DrvPackerType::Pack($ManifestPath, $ElfPath, $FwPath, $CfgPath, $IsSystem, $OutFile, $Key, [bool]$Unsigned)
$tier = if ($IsSystem) { "System" } else { "3rd-Party" }
$sigTag = if ($Unsigned) { "Unsigned" } elseif ($Key -ne "") { "Custom-Ed25519" } else { "Artan-Ed25519" }
$fwTag = if ($FwPath -ne "") { " [+fw:$(Split-Path -Leaf $FwPath)]" } else { "" }
Write-Host "[Artan Driver SDK] Packed $OutFile ($bytes B) [$tier | $sigTag]$fwTag" -ForegroundColor Green
