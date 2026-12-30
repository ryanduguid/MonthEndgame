# Copyright 2026 Ryan Duguid
# SPDX-License-Identifier: AGPL-3.0-or-later
# Additional terms under AGPL-3.0 section 7(b): see NOTICE.

# Local-file monthly close loop. No Xero OAuth.
#
# 1. close-control review of this package's fabricated Varrock sample inputs
#    into close-control-demo/close-loop in the checkout's parent (or -OutputDir).
# 2. close-control view against that pack directory to verify all 4 result files.

[CmdletBinding()]
param(
    [string]$OutputDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
# close-control exits 2 for a REVIEW pack. PowerShell 7+ would otherwise treat
# that native exit as a terminating error when this preference is on.
if (Get-Variable -Name PSNativeCommandUseErrorActionPreference -ErrorAction SilentlyContinue) {
    $PSNativeCommandUseErrorActionPreference = $false
}

if (-not $PSScriptRoot) {
    throw "Run examples/close-loop.ps1 as a file."
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $RepoRoot

function Get-NativeApplication([string]$Name) {
    Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
}

$driver = Get-NativeApplication 'close-control-loop'
if ($driver) {
    if ($OutputDir) {
        & $driver.Source --output $OutputDir
    }
    else {
        & $driver.Source
    }
    if ($LASTEXITCODE -ne 0) { throw "close-control-loop failed with exit code $LASTEXITCODE." }
    return
}
$close = Get-NativeApplication 'close-control'
$cargo = Get-NativeApplication 'cargo'

$ExamplesDir = Join-Path $RepoRoot "examples"
$CurrentCsv = Join-Path $ExamplesDir "current_trial_balance.csv"
$PriorCsv = Join-Path $ExamplesDir "prior_trial_balance.csv"
$MappingCsv = Join-Path $ExamplesDir "account_mapping.csv"
$SubledgerCsv = Join-Path $ExamplesDir "subledger_balances.csv"
$ReviewNoteJson = Join-Path $ExamplesDir "review_note.json"
$RequiredFiles = @($CurrentCsv, $PriorCsv, $MappingCsv, $SubledgerCsv, $ReviewNoteJson)

if (@($RequiredFiles | Where-Object { -not (Test-Path -LiteralPath $_) }).Count -gt 0) {
    $Listed = ($RequiredFiles | ForEach-Object { "  $_" }) -join "`n"
    throw @"
Cannot find the monthly close sample files:
$Listed
Run from a MonthEndgame checkout of packages/monthly-close-control-plane.
"@
}

function Invoke-NativeCli {
    param(
        [Parameter(Mandatory = $true)][string]$CommandName,
        [Parameter(Mandatory = $true)][string]$ComponentRoot,
        [Parameter(Mandatory = $true)][string[]]$Arguments,
        $Executable
    )
    if ($Executable) {
        & $Executable.Source @Arguments
        return
    }
    if (-not (Test-Path -LiteralPath (Join-Path $ComponentRoot "Cargo.toml"))) {
        throw "Cannot find the native $CommandName crate at $ComponentRoot."
    }
    if (-not $cargo) { throw "Cargo is required to run $CommandName from $ComponentRoot." }
    Push-Location -LiteralPath $ComponentRoot
    try { & $cargo.Source run --locked --release --bin $CommandName -- @Arguments }
    finally { Pop-Location }
}

if (-not $OutputDir) {
    # Beside the checkout, not inside it: close-control refuses an --output
    # directory under version control, because a pack names a client's accounts and
    # balances and a .gitignore entry is a convention the next commit can waive.
    # $RepoRoot is this package's directory, so 3 levels leave the checkout behind:
    # monthly-close-control-plane -> packages -> the checkout root -> its parent.
    $DemoParent = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $RepoRoot))
    $OutputDir = Join-Path (Join-Path $DemoParent "close-control-demo") "close-loop"
}

$ReviewArgs = @(
    "review",
    "--current", $CurrentCsv,
    "--prior", $PriorCsv,
    "--mapping", $MappingCsv,
    "--subledger", $SubledgerCsv,
    "--absolute-threshold", "10000",
    "--percentage-threshold", "0.10",
    "--reconciliation-tolerance", "0.01",
    "--review-note", $ReviewNoteJson,
    "--output", $OutputDir
)

Write-Output "close-control review -> $OutputDir"
Invoke-NativeCli -CommandName "close-control" -ComponentRoot $RepoRoot -Arguments $ReviewArgs -Executable $close
# 0 = PASS, 2 = REVIEW/BLOCKED pack. 1 is a malformed input or unusable --output.
if ($LASTEXITCODE -notin 0, 2) {
    throw "close-control review failed with exit code $LASTEXITCODE."
}

$ViewArgs = @(
    "view",
    "--pack-dir", $OutputDir
)

Write-Output "close-control view -> $OutputDir"
Invoke-NativeCli -CommandName "close-control" -ComponentRoot $RepoRoot -Arguments $ViewArgs -Executable $close
if ($LASTEXITCODE -ne 0) {
    throw "close-control view failed with exit code $LASTEXITCODE."
}
