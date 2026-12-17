<#
.SYNOPSIS
    Self-contained tests for scripts/glowy-claude-hooks.ps1 (Claude Code settings merge).
    Uses only temporary files; never touches the real Claude Code settings.
    Exit code = number of failed assertions.

    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\tests\glowy-claude-hooks.tests.ps1
#>
param([string]$RepoRoot = (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)))
$ErrorActionPreference = "Stop"
. (Join-Path $RepoRoot "scripts\glowy-claude-hooks.ps1")

$failures = 0
function Assert-True($cond, $msg) {
    if (-not $cond) { Write-Host "FAIL: $msg"; $script:failures++ } else { Write-Host "ok:   $msg" }
}

$dir = Join-Path $env:TEMP ("glowy-claude-test-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dir | Out-Null
$path = Join-Path $dir "settings.json"
$hookExe = "C:\Users\Some One\AppData\Local\Glowy\bin\glowy-hook.exe"

# 1. Existing settings with unrelated keys and other hooks.
@'
{
  "model": "opus",
  "permissions": { "allow": ["Bash(git status)"], "deny": [] },
  "env": { "FOO": "<bar>" },
  "hooks": {
    "PreToolUse": [ { "matcher": "Bash", "hooks": [ { "type": "command", "command": "my-guard.exe" } ] } ],
    "PermissionRequest": [ { "matcher": "Edit", "hooks": [ { "type": "command", "command": "other-gate.exe" } ] } ],
    "Stop": [ { "hooks": [ { "type": "command", "command": "\"C:\\old\\glowy-hook.exe\" --agent claude-code --event Stop" }, { "type": "command", "command": "notify.exe" } ] } ]
  }
}
'@ | Set-Content -Path $path -Encoding UTF8

$s = Read-ClaudeSettings $path
$s = Add-GlowyClaudeHooks -Settings $s -HookExe $hookExe -ApprovalTimeoutSecs 86400 -InternalTimeoutSecs 86340
Write-ClaudeSettings -Path $path -Settings $s
$out = Get-Content $path -Raw | ConvertFrom-Json

Assert-True ($out.model -eq "opus") "unrelated scalar kept"
Assert-True (@($out.permissions.allow).Count -eq 1 -and $out.permissions.allow[0] -eq "Bash(git status)") "permissions kept"
Assert-True ($out.env.FOO -eq "<bar>") "special characters round-trip"
Assert-True ($out.permissions.deny -is [array] -and @($out.permissions.deny).Count -eq 0) "empty array kept as array"
Assert-True ((Test-Path "$path.glowy-backup")) "backup written"

$pr = @($out.hooks.PermissionRequest)
Assert-True ($pr.Count -eq 2) "PermissionRequest: other gate kept + glowy added"
$glowyPr = $pr[1]
Assert-True ($glowyPr.matcher -eq "*") "gate matcher"
Assert-True ($glowyPr.hooks -is [array]) "hooks serialized as array"
$h = $glowyPr.hooks[0]
Assert-True ($h.command -eq $hookExe) "exec-form command is the exe path"
Assert-True (($h.args -join " ") -eq "--agent claude-code --event PermissionRequest --fallback force-ask --timeout-secs 86340") "gate args"
Assert-True ($h.timeout -eq 86400) "gate timeout"

$stop = @($out.hooks.Stop)
Assert-True ($stop.Count -eq 2) "Stop: user group kept, glowy group added"
Assert-True (@($stop[0].hooks).Count -eq 1 -and $stop[0].hooks[0].command -eq "notify.exe") "old glowy handler stripped from mixed group"
Assert-True (($stop[1].hooks[0].args -join " ") -eq "--agent claude-code --event Stop --timeout-secs 2") "state args"
Assert-True (-not ($stop[1].PSObject.Properties.Name -contains "matcher")) "no matcher on Stop"
Assert-True (@($out.hooks.PreToolUse).Count -eq 1 -and $out.hooks.PreToolUse[0].hooks[0].command -eq "my-guard.exe") "PreToolUse untouched"
Assert-True ((($out.hooks.SessionEnd[0].hooks[0].args) -join " ") -like "*--timeout-secs 1") "SessionEnd short timeout"

$inMemory = Get-OtherPermissionRequestHooks $s
Assert-True ($inMemory.Count -eq 1 -and $inMemory[0] -eq "other-gate.exe") "conflict detection on in-memory settings"
$twice = Add-GlowyClaudeHooks -Settings $s -HookExe $hookExe
Assert-True (@($twice.hooks["PermissionRequest"]).Count -eq 2) "in-memory re-add does not duplicate"
$others = Get-OtherPermissionRequestHooks $out
Assert-True ($others.Count -eq 1 -and $others[0] -eq "other-gate.exe") "conflict detection"

# 2. Idempotent re-install.
$s2 = Add-GlowyClaudeHooks -Settings (Read-ClaudeSettings $path) -HookExe $hookExe
Write-ClaudeSettings -Path $path -Settings $s2
$out2 = Get-Content $path -Raw | ConvertFrom-Json
Assert-True (@($out2.hooks.PermissionRequest).Count -eq 2) "re-install does not duplicate"
Assert-True (@($out2.hooks.Stop).Count -eq 2) "re-install does not duplicate Stop"

# 3. Uninstall restores the non-glowy hooks only.
$s3 = Remove-GlowyClaudeHooksFromSettings (Read-ClaudeSettings $path)
Write-ClaudeSettings -Path $path -Settings $s3
$out3 = Get-Content $path -Raw | ConvertFrom-Json
$events = @($out3.hooks.PSObject.Properties | ForEach-Object { $_.Name }) -join ","
Assert-True ($events -eq "PreToolUse,PermissionRequest,Stop") "only user events remain ($events)"
Assert-True (-not ((Get-Content $path -Raw) -match "glowy-hook")) "no glowy-hook left"

# 4. Missing file / no hooks at all.
$fresh = Join-Path $dir "fresh\settings.json"
$s4 = Add-GlowyClaudeHooks -Settings (Read-ClaudeSettings $fresh) -HookExe $hookExe
Write-ClaudeSettings -Path $fresh -Settings $s4
$out4 = Get-Content $fresh -Raw | ConvertFrom-Json
Assert-True (@($out4.hooks.PSObject.Properties).Count -eq 8) "fresh install registers 8 events"
$s5 = Remove-GlowyClaudeHooksFromSettings (Read-ClaudeSettings $fresh)
Write-ClaudeSettings -Path $fresh -Settings $s5
$out5 = Get-Content $fresh -Raw | ConvertFrom-Json
Assert-True (-not ($out5.PSObject.Properties.Name -contains "hooks")) "uninstall removes empty hooks key"

Remove-Item -Recurse -Force $dir
Write-Host ""
Write-Host "Failures: $failures"
exit $failures
