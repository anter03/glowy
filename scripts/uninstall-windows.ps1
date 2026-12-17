<#
.SYNOPSIS
    Per-user uninstaller for Glowy on Windows 11 (no administrator rights required).

.DESCRIPTION
    Removes the `glowy-gatekeeper` entry from `%USERPROFILE%\.gemini\config\hooks.json`
    and every Glowy hook from Claude Code's user settings (preserving all other
    hooks and settings), removes the Start Menu shortcut, and deletes
    `%LOCALAPPDATA%\Glowy\bin`. Pass `-RemoveConfig` to also delete `config.json`.
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Glowy"),
    [string]$HooksPath = (Join-Path $env:USERPROFILE ".gemini\config\hooks.json"),
    [string]$ClaudeSettingsPath = "",
    [switch]$RemoveConfig
)

$ErrorActionPreference = "Stop"

function Write-Utf8NoBom {
    param([string]$Path, [string]$Content)
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Content, $utf8NoBom)
}

# 1. Stop running Glowy installed binary if active.
$binDir = Join-Path $InstallDir "bin"
$targetGlowy = Join-Path $binDir "glowy.exe"
Get-Process -Name "glowy" -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -eq $targetGlowy } catch { $false }
} | Stop-Process -Force -ErrorAction SilentlyContinue

# 2. Remove only `glowy-gatekeeper` from hooks.json.
if (Test-Path $HooksPath) {
    $raw = [System.IO.File]::ReadAllText($HooksPath, [System.Text.Encoding]::UTF8).Trim()
    if ($raw.Length -gt 0) {
        $parsed = $raw | ConvertFrom-Json
        $rootMap = [ordered]@{}
        foreach ($prop in $parsed.PSObject.Properties) {
            if ($prop.Name -ne "glowy-gatekeeper") {
                $rootMap[$prop.Name] = $prop.Value
            }
        }
        $jsonOut = if ($rootMap.Count -eq 0) { "{}`n" } else { ($rootMap | ConvertTo-Json -Depth 10) + "`n" }
        Write-Utf8NoBom -Path $HooksPath -Content $jsonOut
    }
}

# 2b. Remove Glowy hooks from Claude Code settings (only if any are present).
$claudeHelper = Join-Path (Split-Path -Parent $MyInvocation.MyCommand.Path) "glowy-claude-hooks.ps1"
if (Test-Path $claudeHelper) {
    . $claudeHelper
    if (-not $ClaudeSettingsPath) {
        $ClaudeSettingsPath = Get-ClaudeSettingsPath
    }
    if ((Test-Path $ClaudeSettingsPath) -and
        ([System.IO.File]::ReadAllText($ClaudeSettingsPath) -match '(?i)glowy-hook')) {
        $claudeSettings = Remove-GlowyClaudeHooksFromSettings (Read-ClaudeSettings $ClaudeSettingsPath)
        Write-ClaudeSettings -Path $ClaudeSettingsPath -Settings $claudeSettings
        Write-Host "Removed Glowy hooks from $ClaudeSettingsPath (backup: $ClaudeSettingsPath.glowy-backup)."
    }
} else {
    Write-Warning "Helper '$claudeHelper' not found; Claude Code hooks (if any) were not removed."
}

# 3. Remove Start Menu & Startup shortcuts (ignore if folders are restricted).
foreach ($rel in @(
    "Microsoft\Windows\Start Menu\Programs\Glowy.lnk",
    "Microsoft\Windows\Start Menu\Programs\Startup\Glowy.lnk"
)) {
    try {
        $shortcutPath = Join-Path $env:APPDATA $rel
        if (Test-Path $shortcutPath) {
            Remove-Item -Force $shortcutPath -ErrorAction SilentlyContinue
        }
    } catch {
        # Non-fatal on restricted environments.
    }
}

# 4. Remove installed binaries (and optionally user config).
if ($RemoveConfig) {
    if (Test-Path $InstallDir) {
        Remove-Item -Recurse -Force $InstallDir
    }
} elseif (Test-Path $binDir) {
    Remove-Item -Recurse -Force $binDir
}

Write-Host "Glowy has been uninstalled."
if (-not $RemoveConfig -and (Test-Path (Join-Path $InstallDir "config.json"))) {
    Write-Host "User config kept at $(Join-Path $InstallDir 'config.json') (re-run with -RemoveConfig to delete it)."
}
