<#
.SYNOPSIS
    Validates and builds the static GitHub Pages Artan OS Store & OTA repository.
    Runs natively on Windows PowerShell with zero Python required via `scripts/dotnet/GitHubRepoBuilder.cs`.

.EXAMPLE
    .\scripts\build-github-repo.ps1 -ValidateOnly
    .\scripts\build-github-repo.ps1 -SyncAppsDir build\apps -ReleaseTag store-v1
    .\scripts\build-github-repo.ps1 -OutDir dist\gh-pages
#>
param(
    [string]$StoreDir = "",
    [string]$OutDir = "",
    [string]$Repo = "onurkolofficial/Artan-OS",
    [string]$SyncAppsDir = "",
    [string]$ReleaseTag = "",
    [string]$Developer = "artan",
    [switch]$ValidateOnly
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot

$csPath = Join-Path $PSScriptRoot "dotnet\GitHubRepoBuilder.cs"
$ghHash = (Get-FileHash -Path $csPath -Algorithm SHA256).Hash.Substring(0, 8)
$BuilderTypeName = "GitHubRepoBuilder_$ghHash"
if (-not ($BuilderTypeName -as [type])) {
    $src = [System.IO.File]::ReadAllText($csPath, [System.Text.Encoding]::UTF8) -replace "public static class GitHubRepoBuilder\b", "public static class $BuilderTypeName"
    Add-Type -TypeDefinition $src
}
$BuilderType = $BuilderTypeName -as [type]

$resolvedStoreDir = if ($StoreDir.Trim() -ne "") {
    if ([System.IO.Path]::IsPathRooted($StoreDir)) { $StoreDir } else { [System.IO.Path]::GetFullPath((Join-Path $RootDir $StoreDir)) }
} else {
    Join-Path $RootDir "store"
}

if ($SyncAppsDir.Trim() -ne "") {
    $resolvedAppsDir = if ([System.IO.Path]::IsPathRooted($SyncAppsDir)) {
        $SyncAppsDir
    } else {
        [System.IO.Path]::GetFullPath((Join-Path $RootDir $SyncAppsDir))
    }
    $synced = $BuilderType::SyncAppsFromDir($resolvedStoreDir, $resolvedAppsDir, $ReleaseTag, $Repo, $Developer)
    Write-Host "[GH-STORE] Synced $synced .artapp package(s) into $(Join-Path $resolvedStoreDir 'apps.json') (tag=$($ReleaseTag.Trim()))" -ForegroundColor Cyan
}

$valMsg = $BuilderType::ValidateRegistry($resolvedStoreDir)
if ($ValidateOnly) {
    Write-Host $valMsg -ForegroundColor Green
    exit 0
}

$resolvedOutDir = if ($OutDir.Trim() -ne "") {
    if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { [System.IO.Path]::GetFullPath((Join-Path $RootDir $OutDir)) }
} else {
    Join-Path $RootDir "dist\gh-pages"
}

$buildMsg = $BuilderType::BuildStaticSite($resolvedStoreDir, $resolvedOutDir, $Repo)
Write-Host $buildMsg -ForegroundColor Green
