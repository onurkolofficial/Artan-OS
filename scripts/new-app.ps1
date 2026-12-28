<#
.SYNOPSIS
    Scaffolds a new standalone Artan OS MVC application project ready for build-app.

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
$PyScript = Join-Path $PSScriptRoot "new-app.py"

$PyArgs = @($PyScript, $Name, "--layout", $Layout, "--category", $Category, "--author", $Author, "--out-dir", $OutDir)
if ($Id -ne "")    { $PyArgs += @("--id", $Id) }
if ($Title -ne "") { $PyArgs += @("--title", $Title) }
if ($Force)        { $PyArgs += "--force" }

if (Get-Command py -ErrorAction SilentlyContinue) {
    & py -3 @PyArgs
    exit $LASTEXITCODE
} elseif (Get-Command python -ErrorAction SilentlyContinue) {
    & python @PyArgs
    exit $LASTEXITCODE
} else {
    throw "Python 3.8+ is required to run scripts\new-app.ps1."
}
