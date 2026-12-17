<#
.SYNOPSIS
    Shared helpers to add/remove Glowy hooks in Claude Code's settings.json.

.DESCRIPTION
    Dot-sourced by install-windows.ps1 and uninstall-windows.ps1. Works on
    Windows PowerShell 5.1 and PowerShell 7+. All functions are pure
    transformations on parsed JSON objects except Read-/Write-ClaudeSettings.

    Glowy handlers are recognized by a `command` that points to
    `glowy-hook.exe`; every other hook, matcher group, and setting is preserved.
#>

# Events Glowy registers for Claude Code. `Matcher` is only set for events
# whose matcher filters tool names; other events fire for every occurrence.
$script:GlowyClaudeEvents = @(
    @{ Event = "SessionStart";       Matcher = $null; Kind = "state" },
    @{ Event = "UserPromptSubmit";   Matcher = $null; Kind = "state" },
    @{ Event = "PermissionRequest";  Matcher = "*";   Kind = "gate" },
    @{ Event = "PostToolUse";        Matcher = "*";   Kind = "state" },
    @{ Event = "PostToolUseFailure"; Matcher = "*";   Kind = "state" },
    @{ Event = "Stop";               Matcher = $null; Kind = "state" },
    @{ Event = "SubagentStop";       Matcher = $null; Kind = "state" },
    @{ Event = "SessionEnd";         Matcher = $null; Kind = "state" }
)

function Get-ClaudeSettingsPath {
    if ($env:CLAUDE_CONFIG_DIR) {
        return (Join-Path $env:CLAUDE_CONFIG_DIR "settings.json")
    }
    return (Join-Path $env:USERPROFILE ".claude\settings.json")
}

function ConvertTo-NonNullArray {
    param($Value)
    # `@($null)` has one element in PowerShell; filter nulls explicitly.
    return , @($Value | Where-Object { $null -ne $_ })
}

function Test-IsGlowyHandler {
    param($Handler)
    # Handlers are PSCustomObjects when read from JSON and ordered dictionaries
    # when freshly built here; Get-JsonProperty handles both.
    $command = Get-JsonProperty $Handler "command"
    if ($null -eq $command) { return $false }
    return ([string]$command) -match '(?i)glowy-hook(\.exe)?'
}

function Get-JsonProperty {
    param($Object, [string]$Name)
    if ($null -eq $Object) { return $null }
    if ($Object -is [System.Collections.IDictionary]) {
        if ($Object.Contains($Name)) { return $Object[$Name] }
        return $null
    }
    $prop = $Object.PSObject.Properties[$Name]
    if ($null -eq $prop) { return $null }
    return $prop.Value
}

function Remove-GlowyClaudeHooks {
    <#
    Returns an ordered dictionary of event -> matcher groups with every Glowy
    handler removed. Groups left without handlers and events left without
    groups are dropped.
    #>
    param($HooksObject)
    $result = [ordered]@{}
    if ($null -eq $HooksObject) { return $result }

    $names = if ($HooksObject -is [System.Collections.IDictionary]) {
        @($HooksObject.Keys)
    } else {
        @($HooksObject.PSObject.Properties | ForEach-Object { $_.Name })
    }

    foreach ($eventName in $names) {
        $keptGroups = @()
        foreach ($group in (ConvertTo-NonNullArray (Get-JsonProperty $HooksObject $eventName))) {
            $handlers = ConvertTo-NonNullArray (Get-JsonProperty $group "hooks")
            $kept = @($handlers | Where-Object { -not (Test-IsGlowyHandler $_) })
            if ($handlers.Count -gt 0 -and $kept.Count -eq 0) {
                continue
            }
            if ($kept.Count -ne $handlers.Count) {
                $group.hooks = $kept
            }
            $keptGroups += , $group
        }
        if ($keptGroups.Count -gt 0) {
            $result[$eventName] = $keptGroups
        }
    }
    return $result
}

function New-GlowyClaudeGroup {
    param(
        [hashtable]$Spec,
        [string]$HookExe,
        [string]$Fallback,
        [int]$ApprovalTimeoutSecs,
        [int]$InternalTimeoutSecs,
        [string]$GateMatcher
    )
    $cliArgs = @("--agent", "claude-code", "--event", $Spec.Event)
    if ($Spec.Kind -eq "gate") {
        $cliArgs += @("--fallback", $Fallback, "--timeout-secs", [string]$InternalTimeoutSecs)
        $timeout = $ApprovalTimeoutSecs
    } else {
        # SessionEnd hooks share a short budget; keep state updates snappy.
        $internal = if ($Spec.Event -eq "SessionEnd") { 1 } else { 2 }
        $cliArgs += @("--timeout-secs", [string]$internal)
        $timeout = 5
    }

    $handler = [ordered]@{
        type    = "command"
        command = $HookExe
        args    = $cliArgs
        timeout = $timeout
    }
    $group = [ordered]@{}
    if ($Spec.Kind -eq "gate") {
        $group["matcher"] = $GateMatcher
    } elseif ($null -ne $Spec.Matcher) {
        $group["matcher"] = $Spec.Matcher
    }
    $group["hooks"] = @($handler)
    return $group
}

function Add-GlowyClaudeHooks {
    <#
    Returns the settings object with Glowy hooks (re)installed under `hooks`.
    Existing Glowy handlers are removed first, so re-running is idempotent.
    #>
    param(
        $Settings,
        [string]$HookExe,
        [string]$Fallback = "force-ask",
        [int]$ApprovalTimeoutSecs = 86400,
        [int]$InternalTimeoutSecs = 86340,
        [string]$GateMatcher = "*"
    )
    if ($null -eq $Settings) { $Settings = [pscustomobject]@{} }

    $merged = Remove-GlowyClaudeHooks (Get-JsonProperty $Settings "hooks")
    foreach ($spec in $script:GlowyClaudeEvents) {
        $group = New-GlowyClaudeGroup -Spec $spec -HookExe $HookExe -Fallback $Fallback `
            -ApprovalTimeoutSecs $ApprovalTimeoutSecs -InternalTimeoutSecs $InternalTimeoutSecs `
            -GateMatcher $GateMatcher
        $existing = @()
        if ($merged.Contains($spec.Event)) { $existing = @($merged[$spec.Event]) }
        $merged[$spec.Event] = @($existing + , $group)
    }

    Set-JsonProperty -Object $Settings -Name "hooks" -Value $merged
    return $Settings
}

function Remove-GlowyClaudeHooksFromSettings {
    param($Settings)
    if ($null -eq $Settings) { return $Settings }
    $hooks = Get-JsonProperty $Settings "hooks"
    if ($null -eq $hooks) { return $Settings }
    $remaining = Remove-GlowyClaudeHooks $hooks
    if ($remaining.Count -gt 0) {
        Set-JsonProperty -Object $Settings -Name "hooks" -Value $remaining
    } else {
        $Settings.PSObject.Properties.Remove("hooks")
    }
    return $Settings
}

function Set-JsonProperty {
    param($Object, [string]$Name, $Value)
    if ($Object.PSObject.Properties[$Name]) {
        $Object.$Name = $Value
    } else {
        $Object | Add-Member -NotePropertyName $Name -NotePropertyValue $Value
    }
}

function Get-OtherPermissionRequestHooks {
    <# Lists non-Glowy PermissionRequest handler commands (possible conflicts). #>
    param($Settings)
    $found = @()
    $hooks = Get-JsonProperty $Settings "hooks"
    foreach ($group in (ConvertTo-NonNullArray (Get-JsonProperty $hooks "PermissionRequest"))) {
        foreach ($handler in (ConvertTo-NonNullArray (Get-JsonProperty $group "hooks"))) {
            if (-not (Test-IsGlowyHandler $handler)) {
                $label = Get-JsonProperty $handler "command"
                if (-not $label) { $label = Get-JsonProperty $handler "url" }
                if (-not $label) { $label = "(unnamed handler)" }
                $found += [string]$label
            }
        }
    }
    return , $found
}

function Read-ClaudeSettings {
    param([string]$Path)
    if (-not (Test-Path $Path)) { return [pscustomobject]@{} }
    $raw = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8).Trim()
    if ($raw.Length -eq 0) { return [pscustomobject]@{} }
    $parsed = $raw | ConvertFrom-Json
    if ($null -eq $parsed -or $parsed -isnot [System.Management.Automation.PSCustomObject]) {
        throw "Claude Code settings at '$Path' are not a JSON object; refusing to modify them."
    }
    return $parsed
}

function Write-ClaudeSettings {
    param([string]$Path, $Settings)
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    if (Test-Path $Path) {
        Copy-Item -Force $Path "$Path.glowy-backup"
    }
    $json = ($Settings | ConvertTo-Json -Depth 64) + "`n"
    # Validate before writing so a serialization problem can never corrupt the file.
    $null = $json | ConvertFrom-Json
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $json, $utf8NoBom)
}
