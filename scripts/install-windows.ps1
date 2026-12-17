<#
.SYNOPSIS
    Per-user installer for Glowy on Windows 11 (no administrator rights required).

.DESCRIPTION
    Installs `glowy.exe` and `glowy-hook.exe` into `%LOCALAPPDATA%\Glowy\bin`,
    registers Glowy's hooks for the selected agent(s) (preserving any existing
    hooks and settings), and optionally creates a Start Menu shortcut.
    Auto-start with Windows is NOT enabled.

    -Agent antigravity  (default) `glowy-gatekeeper` group in `%USERPROFILE%\.gemini\config\hooks.json`
    -Agent claude-code  Glowy hooks in Claude Code's user settings (`%USERPROFILE%\.claude\settings.json`,
                        or `%CLAUDE_CONFIG_DIR%\settings.json`), gating on `PermissionRequest`
    -Agent all          both
#>
[CmdletBinding()]
param(
    [ValidateSet("antigravity", "claude-code", "all")]
    [string]$Agent = "antigravity",
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Glowy"),
    [string]$HooksPath = (Join-Path $env:USERPROFILE ".gemini\config\hooks.json"),
    [string]$Matcher = "run_command",
    [string]$ClaudeSettingsPath = "",
    [string]$ClaudeMatcher = "*",
    [ValidateSet("force-ask", "deny")]
    [string]$Fallback = "force-ask",
    [ValidateRange(10, 604800)]
    [int]$ApprovalTimeoutSecs = 86400,
    [switch]$DisableConflictingHooks,
    [switch]$AutoStart,
    [switch]$NoShortcut
)

$ErrorActionPreference = "Stop"

$installAntigravity = $Agent -in @("antigravity", "all")
$installClaude = $Agent -in @("claude-code", "all")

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

if ($installClaude) {
    $claudeHelper = Join-Path $scriptDir "glowy-claude-hooks.ps1"
    if (-not (Test-Path $claudeHelper)) {
        throw "Missing helper script '$claudeHelper' required for -Agent $Agent."
    }
    . $claudeHelper
    if (-not $ClaudeSettingsPath) {
        $ClaudeSettingsPath = Get-ClaudeSettingsPath
    }
    # Parse Claude settings before touching anything, so invalid JSON aborts early.
    $claudeSettings = Read-ClaudeSettings $ClaudeSettingsPath
}

$bins = Resolve-BinarySource -ScriptDir $scriptDir

$binDir = Join-Path $InstallDir "bin"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

function Copy-FileWithRetry {
    param(
        [string]$Source,
        [string]$Destination,
        [int]$MaxAttempts = 10,
        [int]$DelayMs = 200
    )
    for ($attempt = 1; $attempt -le $MaxAttempts; $attempt++) {
        try {
            Copy-Item -Force $Source $Destination
            return
        } catch [System.IO.IOException] {
            if ($attempt -eq $MaxAttempts) {
                throw
            }
            Start-Sleep -Milliseconds $DelayMs
        }
    }
}

# Stop a running glowy.exe instance if it is currently locking the target binary,
# wait for Windows to release the file handle, and remember to relaunch it afterward.
$targetGlowy = Join-Path $binDir "glowy.exe"
$targetHook = Join-Path $binDir "glowy-hook.exe"
$runningGlowy = @(Get-Process -Name "glowy" -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -ieq $targetGlowy } catch { $false }
})
$wasRunning = $runningGlowy.Count -gt 0
if ($wasRunning) {
    $runningGlowy | Stop-Process -Force -ErrorAction SilentlyContinue
    $runningGlowy | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 250
}

Copy-FileWithRetry -Source $bins.Glowy -Destination $targetGlowy
Copy-FileWithRetry -Source $bins.Hook -Destination $targetHook

# Keep internal hook timeout strictly shorter than the agent's hook timeout so
# glowy-hook always emits a safe fallback before the agent gives up on it.
$internalTimeoutSecs = [Math]::Max(5, $ApprovalTimeoutSecs - 60)
if ($internalTimeoutSecs -ge $ApprovalTimeoutSecs) {
    $internalTimeoutSecs = [Math]::Max(1, $ApprovalTimeoutSecs - 5)
}

if ($installAntigravity) {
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
                        command = "$quotedHook --agent antigravity --event PreToolUse --fallback $Fallback --timeout-secs $internalTimeoutSecs"
                        timeout = $ApprovalTimeoutSecs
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

    # Safely merge into existing hooks.json without touching unrelated hooks,
    # while detecting other active PreToolUse gatekeepers (e.g. coucou) that would
    # otherwise return `ask`/`force_ask` and trigger duplicate Antigravity prompts.
    $rootMap = [ordered]@{}
    $conflictingHooks = @()
    if (Test-Path $HooksPath) {
        $raw = [System.IO.File]::ReadAllText($HooksPath, [System.Text.Encoding]::UTF8).Trim()
        if ($raw.Length -gt 0) {
            $parsed = $raw | ConvertFrom-Json
            foreach ($prop in $parsed.PSObject.Properties) {
                $hookName = $prop.Name
                $hookVal = $prop.Value
                if ($hookName -ne "glowy-gatekeeper" -and $null -ne $hookVal) {
                    $isEnabled = $true
                    if ($hookVal.PSObject.Properties.Name -contains "enabled") {
                        $isEnabled = [bool]$hookVal.enabled
                    }
                    $hasPreToolUse = ($hookVal.PSObject.Properties.Name -contains "PreToolUse") -and ($null -ne $hookVal.PreToolUse)
                    if ($isEnabled -and $hasPreToolUse) {
                        if ($DisableConflictingHooks) {
                            if ($hookVal.PSObject.Properties.Name -contains "enabled") {
                                $hookVal.enabled = $false
                            } else {
                                $rebuilt = [ordered]@{ enabled = $false }
                                foreach ($sub in $hookVal.PSObject.Properties) {
                                    $rebuilt[$sub.Name] = $sub.Value
                                }
                                $hookVal = [pscustomobject]$rebuilt
                            }
                        }
                        $conflictingHooks += $hookName
                    }
                }
                $rootMap[$hookName] = $hookVal
            }
        }
    }
    $rootMap["glowy-gatekeeper"] = $glowyHookGroup

    $jsonOut = ($rootMap | ConvertTo-Json -Depth 10) + "`n"
    Write-Utf8NoBom -Path $HooksPath -Content $jsonOut

    if ($conflictingHooks.Count -gt 0) {
        $joined = $conflictingHooks -join ", "
        if ($DisableConflictingHooks) {
            Write-Host "Disabled conflicting PreToolUse hook group(s) in hooks.json: $joined"
        } else {
            Write-Warning "Detected other active PreToolUse hook group(s) in ${HooksPath}: $joined. Antigravity runs all active PreToolUse hooks sequentially; if another gatekeeper (such as coucou) is closed and returns 'ask', Antigravity will show a duplicate permission prompt after you approve in Glowy. Re-run with -DisableConflictingHooks to set 'enabled: false' on them."
        }
    }
}

if ($installClaude) {
    # Exec-form hooks (`command` + `args`) run glowy-hook.exe directly, with no
    # shell in between, so paths with spaces need no quoting. A backup of the
    # previous file is kept as settings.json.glowy-backup.
    $claudeSettings = Add-GlowyClaudeHooks -Settings $claudeSettings -HookExe $targetHook `
        -Fallback $Fallback -ApprovalTimeoutSecs $ApprovalTimeoutSecs `
        -InternalTimeoutSecs $internalTimeoutSecs -GateMatcher $ClaudeMatcher
    Write-ClaudeSettings -Path $ClaudeSettingsPath -Settings $claudeSettings

    $otherGates = Get-OtherPermissionRequestHooks $claudeSettings
    if ($otherGates.Count -gt 0) {
        Write-Warning "Other PermissionRequest hook(s) found in ${ClaudeSettingsPath}: $($otherGates -join ', '). They may answer Claude Code's permission dialog before or instead of Glowy. Glowy does not change them; review them if you see unexpected prompts."
    }
}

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

if ($wasRunning) {
    Start-Process -FilePath $targetGlowy -WorkingDirectory $binDir
}

Write-Host ""
Write-Host "Glowy installed successfully (per-user, no admin rights required)."
Write-Host "  Binaries : $binDir"
if ($installAntigravity) {
    Write-Host "  Antigravity hooks : $HooksPath (PreToolUse matcher: $Matcher, timeout: ${ApprovalTimeoutSecs}s)"
}
if ($installClaude) {
    Write-Host "  Claude Code hooks : $ClaudeSettingsPath (PermissionRequest matcher: $ClaudeMatcher, timeout: ${ApprovalTimeoutSecs}s)"
}
Write-Host "  AutoStart: $(if ($AutoStart) { 'Enabled' } else { 'Disabled (toggle via right-click menu)' })"
if ($wasRunning) {
    Write-Host "  Status   : Glowy restarted automatically."
}
Write-Host ""
Write-Host "Next steps:"
$step = 1
if (-not $wasRunning) {
    Write-Host "  $step. Launch Glowy from the Start Menu or run: `"$targetGlowy`""
    $step++
}
if ($installAntigravity) {
    Write-Host "  $step. Open a NEW Antigravity conversation to activate the hooks."
    $step++
}
if ($installClaude) {
    Write-Host "  $step. Start a NEW Claude Code session to activate the hooks."
}
