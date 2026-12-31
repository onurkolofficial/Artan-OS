<#
.SYNOPSIS
    Builds an Ed25519-signed Artan OS *.artupd OTA package + manifest.cfg release bundle.
    Runs natively on Windows PowerShell with zero Python required via `scripts/dotnet/ArtUpdPacker.cs`.

.EXAMPLE
    .\scripts\build-update.ps1 -Version 1.0.0.2702 -Summary "Security Patch" -AddFile "/System/Languages/tr-TR.artloc=assets\Languages\tr-TR.artloc"
    .\scripts\build-update.ps1 -Version 1.0.0.2702 -FromBuild -GitHubReleaseTag os-v1.0.0.2702 -OutDir store\updates
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$MinVersion = "1.0.0.2701",
    [ValidateSet("stable", "beta")]
    [string]$Channel = "stable",
    [string]$Summary = "Artan OS System Update",
    [string]$Notes = "Includes system stability and security updates.",
    [string[]]$AddFile = @(),
    [string[]]$AddEfi = @(),
    [string[]]$DeleteFile = @(),
    [switch]$FromBuild,
    [switch]$IncludeKernel,
    [string]$PackageUrlPrefix = "",
    [string]$PackageUrl = "",
    [string]$GitHubReleaseTag = "",
    [string]$GitHubRepo = "onurkolofficial/Artan-OS",
    [string]$Key = "",
    [switch]$Unsigned,
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot

$csPath = Join-Path $PSScriptRoot "dotnet\ArtUpdPacker.cs"
$upHash = (Get-FileHash -Path $csPath -Algorithm SHA256).Hash.Substring(0, 8)
$PackerTypeName = "ArtUpdPacker_$upHash"
if (-not ($PackerTypeName -as [type])) {
    $src = [System.IO.File]::ReadAllText($csPath, [System.Text.Encoding]::UTF8) -replace "public static class ArtUpdPacker\b", "public static class $PackerTypeName"
    Add-Type -ReferencedAssemblies System.Numerics -TypeDefinition $src
}
$PackerType = $PackerTypeName -as [type]
$EntryType  = "$PackerTypeName+UpdateEntrySpec" -as [type]

$listType = [System.Collections.Generic.List``1].MakeGenericType($EntryType)
$entries = [System.Activator]::CreateInstance($listType)

if ($FromBuild) {
    $collected = $PackerType::CollectFromBuild($RootDir, [bool]$IncludeKernel)
    foreach ($e in $collected) { $entries.Add($e) }
}

function Parse-Mapping {
    param([string]$Raw)
    $eq = $Raw.IndexOf('=')
    if ($eq -lt 0) { throw "Expected <dest_path>=<local_file>, got: $Raw" }
    $dest = $Raw.Substring(0, $eq).Trim()
    $local = $Raw.Substring($eq + 1).Trim()
    $fullLocal = if ([System.IO.Path]::IsPathRooted($local)) { $local } else { Join-Path $RootDir $local }
    if (-not (Test-Path $fullLocal -PathType Leaf)) {
        throw "Local source file not found: $local"
    }
    return @($dest, $fullLocal)
}

foreach ($spec in $AddFile) {
    if ([string]::IsNullOrWhiteSpace($spec)) { continue }
    $pair = Parse-Mapping $spec
    $bytes = [System.IO.File]::ReadAllBytes($pair[1])
    $entries.Add($EntryType::WriteFile($PackerType::VolRootVfs, $pair[0], $bytes))
}

foreach ($spec in $AddEfi) {
    if ([string]::IsNullOrWhiteSpace($spec)) { continue }
    $pair = Parse-Mapping $spec
    $bytes = [System.IO.File]::ReadAllBytes($pair[1])
    $entries.Add($EntryType::WriteFile($PackerType::VolEfiEsp, $pair[0], $bytes))
}

foreach ($delPath in $DeleteFile) {
    if ([string]::IsNullOrWhiteSpace($delPath)) { continue }
    $entries.Add($EntryType::DeleteFile($delPath.Trim()))
}

if ($entries.Count -eq 0) {
    throw "No entries specified. Use -AddFile, -AddEfi, -DeleteFile, or -FromBuild."
}

$resolvedOutDir = if ($OutDir.Trim() -ne "") {
    if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $RootDir $OutDir }
} else {
    Join-Path $RootDir "store\updates"
}

$pkgUrlOverride = $PackageUrl.Trim()
if ($pkgUrlOverride -eq "" -and $GitHubReleaseTag.Trim() -ne "") {
    $repoClean = $GitHubRepo.Trim().Trim('/')
    $tagClean = $GitHubReleaseTag.Trim()
    $pkgName = "artan-os-$($Version.Trim()).artupd"
    $pkgUrlOverride = "https://github.com/$repoClean/releases/download/$tagClean/$pkgName"
}

$info = $PackerType::WriteReleaseBundle(
    $resolvedOutDir,
    $Channel,
    $Version,
    $MinVersion,
    $Summary,
    $Notes,
    $entries,
    $Key.Trim(),
    [bool]$Unsigned,
    $PackageUrlPrefix.Trim(),
    $pkgUrlOverride,
    $false
)

$sigLabel = if ($Unsigned) { "Unsigned" } elseif ($Key.Trim() -ne "") { "Custom-Ed25519" } else { "Artan-Official-Ed25519" }
Write-Host "[ARTUPD] Built $($info.PackagePath) ($($info.PackageSize) bytes, $($entries.Count) entries, $sigLabel)" -ForegroundColor Green
Write-Host "[ARTUPD] SHA-256 : $($info.PackageSha256)" -ForegroundColor Cyan
Write-Host "[ARTUPD] Manifest: $($info.ManifestPath)" -ForegroundColor Cyan
