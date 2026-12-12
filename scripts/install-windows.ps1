<#
.SYNOPSIS
    Per-user installer for Glowy on Windows 11 (no administrator rights required).

.DESCRIPTION
    Installs `glowy.exe` and `glowy-hook.exe` into `%LOCALAPPDATA%\Glowy\bin`,
    registers the `glowy-gatekeeper` hooks in `%USERPROFILE%\.gemini\config\hooks.json`
    (preserving any existing hooks), and optionally creates a Start Menu shortcut.
    Auto-start with Windows is NOT enabled.
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Glowy"),
    [string]$HooksPath = (Join-Path $env:USERPROFILE ".gemini\config\hooks.json"),
    [string]$Matcher = "run_command",
    [ValidateSet("force-ask", "deny")]
    [string]$Fallback = "force-ask",
    [switch]$AutoStart,
    [switch]$NoShortcut
)

$ErrorActionPreference = "Stop"

function Resolve-BinarySource {
    param([string]$ScriptDir)

    # Case 1: Portable release zip (binaries sit next to this script).
    $localGlowy = Join-Path $ScriptDir "glowy.exe"
    $localHook = Join-Path $ScriptDir "glowy-hook.exe"
    if ((Test-Path $localGlowy) -and (Test-Path $localHook)) {
        return @{ Glowy = $localGlowy; Hook = $localHook }
    }

    # Case 2: Source repository build (`target\release\`).
    $repoRoot = Split-Path -Parent $ScriptDir
    $relGlowy = Join-Path $repoRoot "target\release\glowy.exe"
    $relHook = Join-Path $repoRoot "target\release\glowy-hook.exe"
    if ((Test-Path $relGlowy) -and (Test-Path $relHook)) {
        return @{ Glowy = $relGlowy; Hook = $relHook }
    }

    throw "Could not find glowy.exe and glowy-hook.exe. Either extract the release zip or run 'cargo build --workspace --release' first."
}

function Write-Utf8NoBom {
    param([string]$Path, [string]$Content)
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Content, $utf8NoBom)
}

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$bins = Resolve-BinarySource -ScriptDir $scriptDir

$binDir = Join-Path $InstallDir "bin"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

# Stop a running glowy.exe instance if it is currently locking the target binary.
$targetGlowy = Join-Path $binDir "glowy.exe"
$targetHook = Join-Path $binDir "glowy-hook.exe"
Get-Process -Name "glowy" -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -eq $targetGlowy } catch { $false }
} | Stop-Process -Force -ErrorAction SilentlyContinue

Copy-Item -Force $bins.Glowy $targetGlowy
Copy-Item -Force $bins.Hook $targetHook

# Build the Antigravity hook group pointing to the fixed per-user hook binary.
$quotedHook = "`"$targetHook`""
$glowyHookGroup = [ordered]@{
    enabled       = $true
    SessionStart  = @(
        [ordered]@{
            type    = "command"
            command = "$quotedHook --agent antigravity --event SessionStart --timeout-secs 2"
            timeout = 5
        }
    )
    PreInvocation = @(
        [ordered]@{
            type    = "command"
            command = "$quotedHook --agent antigravity --event PreInvocation --timeout-secs 2"
            timeout = 5
        }
    )
    PreToolUse    = @(
        [ordered]@{
            matcher = $Matcher
            hooks   = @(
                [ordered]@{
                    type    = "command"
                    command = "$quotedHook --agent antigravity --event PreToolUse --fallback $Fallback --timeout-secs 110"
                    timeout = 120
                }
            )
        }
    )
    PostToolUse   = @(
        [ordered]@{
            matcher = "*"
            hooks   = @(
                [ordered]@{
                    type    = "command"
                    command = "$quotedHook --agent antigravity --event PostToolUse --timeout-secs 2"
                    timeout = 5
                }
            )
        }
    )
    Stop          = @(
        [ordered]@{
            type    = "command"
            command = "$quotedHook --agent antigravity --event Stop --timeout-secs 2"
            timeout = 5
        }
    )
}

# Safely merge into existing hooks.json without touching unrelated hooks.
$rootMap = [ordered]@{}
if (Test-Path $HooksPath) {
    $raw = [System.IO.File]::ReadAllText($HooksPath, [System.Text.Encoding]::UTF8).Trim()
    if ($raw.Length -gt 0) {
        $parsed = $raw | ConvertFrom-Json
        foreach ($prop in $parsed.PSObject.Properties) {
            $rootMap[$prop.Name] = $prop.Value
        }
    }
}
$rootMap["glowy-gatekeeper"] = $glowyHookGroup

$jsonOut = ($rootMap | ConvertTo-Json -Depth 10) + "`n"
Write-Utf8NoBom -Path $HooksPath -Content $jsonOut

# Optional Start Menu shortcut (per-user, no admin, no auto-start).
if (-not $NoShortcut) {
    try {
        $startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
        if (Test-Path $startMenuDir) {
            $shortcutPath = Join-Path $startMenuDir "Glowy.lnk"
            $shell = New-Object -ComObject WScript.Shell
            $shortcut = $shell.CreateShortcut($shortcutPath)
            $shortcut.TargetPath = $targetGlowy
            $shortcut.WorkingDirectory = $binDir
            $shortcut.Description = "Glowy - AI Agent Gatekeeper"
            $shortcut.Save()
        }
    } catch {
        Write-Warning "Could not create Start Menu shortcut (continuing): $_"
    }
}

# Optional per-user Windows Startup shortcut (disabled by default unless -AutoStart is passed).
if ($AutoStart) {
    try {
        $startupDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup"
        if (Test-Path $startupDir) {
            $startupShortcut = Join-Path $startupDir "Glowy.lnk"
            $shell = New-Object -ComObject WScript.Shell
            $shortcut = $shell.CreateShortcut($startupShortcut)
            $shortcut.TargetPath = $targetGlowy
            $shortcut.WorkingDirectory = $binDir
            $shortcut.Description = "Glowy - AI Agent Gatekeeper"
            $shortcut.Save()
        }
    } catch {
        Write-Warning "Could not enable Windows auto-start (continuing): $_"
    }
}

Write-Host ""
Write-Host "Glowy installed successfully (per-user, no admin rights required)."
Write-Host "  Binaries : $binDir"
Write-Host "  Hooks    : $HooksPath (PreToolUse matcher: $Matcher)"
Write-Host "  AutoStart: $(if ($AutoStart) { 'Enabled' } else { 'Disabled (toggle via right-click menu)' })"
Write-Host ""
Write-Host "Next steps:"
Write-Host "  1. Launch Glowy from the Start Menu or run: `"$targetGlowy`""
Write-Host "  2. Open a NEW Antigravity conversation to activate the hooks."
