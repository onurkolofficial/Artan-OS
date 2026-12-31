<#
.SYNOPSIS
    Scaffolds a new standalone Artan OS MVC application project ready for build-app.
    Runs natively on Windows PowerShell with zero Python required via `scripts/dotnet/NewAppGenerator.cs`.

.EXAMPLE
    .\scripts\new-app.ps1 notes -Layout csd -Title "Quick Notes"
    .\scripts\new-app.ps1 dashboard -Layout sidebar -Id "com.acme.dashboard"
#>
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Name,
    [ValidateSet("csd", "tabs", "sidebar", "split", "cli")]
    [string]$Layout = "csd",
    [string]$Id = "",
    [string]$Title = "",
    [string]$Category = "Utilities",
    [string]$Author = "Artan Developer",
    [string]$OutDir = "apps",
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot

$csPath = Join-Path $PSScriptRoot "dotnet\NewAppGenerator.cs"
$genHash = (Get-FileHash -Path $csPath -Algorithm SHA256).Hash.Substring(0, 8)
$GenTypeName = "NewAppGenerator_$genHash"
if (-not ($GenTypeName -as [type])) {
    $src = [System.IO.File]::ReadAllText($csPath, [System.Text.Encoding]::UTF8) -replace "public static class NewAppGenerator\b", "public static class $GenTypeName"
    Add-Type -TypeDefinition $src
}
$GenType = $GenTypeName -as [type]

$slug = $GenType::SanitizeSlug($Name)
$resolvedId = if ($Id.Trim() -ne "") { $Id.Trim() } else { "com.example.$slug" }
$resolvedTitle = if ($Title.Trim() -ne "") { $Title.Trim() } else { $GenType::DefaultTitle($slug) }

$outBase = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $RootDir $OutDir }
$targetPreview = [System.IO.Path]::GetFullPath((Join-Path $outBase "artan_$slug"))
Write-Host "[Artan SDK] Scaffolding '$resolvedTitle' ($resolvedId, layout=$Layout) -> $targetPreview" -ForegroundColor Cyan

$appDir = $GenType::Scaffold($RootDir, $Name, $Layout, $resolvedId, $resolvedTitle, $Category, $Author, $OutDir, [bool]$Force)
$relHint = if ($appDir.StartsWith($RootDir, [System.StringComparison]::OrdinalIgnoreCase)) {
    $GenType::RelPosix($appDir, $RootDir).Replace('/', '\')
} else {
    $appDir
}

Write-Host "[Artan SDK] Created Artan MVC app at $appDir" -ForegroundColor Green
Write-Host "Next step: .\scripts\build-app.ps1 $relHint -Release" -ForegroundColor Yellow
