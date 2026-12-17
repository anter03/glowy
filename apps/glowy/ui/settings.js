(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const btnClose = document.getElementById("btn-close-settings");
  const saveIndicator = document.getElementById("save-indicator");
  const navItems = Array.from(document.querySelectorAll(".nav-item"));
  const panels = {
    general: document.getElementById("sec-general"),
    rules: document.getElementById("sec-rules"),
    sounds: document.getElementById("sec-sounds"),
    appearance: document.getElementById("sec-appearance"),
    status: document.getElementById("sec-status"),
  };

  const optAutostart = document.getElementById("opt-autostart");
  const optDelegateOutside = document.getElementById("opt-delegate-outside-sandbox");
  const btnAddPresets = document.getElementById("btn-add-presets");
  const btnClearRules = document.getElementById("btn-clear-rules");
  const inpRulePattern = document.getElementById("inp-rule-pattern");
  const selRuleKind = document.getElementById("sel-rule-kind");
  const btnAddRule = document.getElementById("btn-add-rule");
  const rulesList = document.getElementById("rules-list");
  const rulesEmpty = document.getElementById("rules-empty");
  const optSoundEnabled = document.getElementById("opt-sound-enabled");
  const optSoundDone = document.getElementById("opt-sound-done");
  const optVolume = document.getElementById("opt-volume");
  const optVolumeLabel = document.getElementById("opt-volume-label");

  const btnTestRequest = document.getElementById("btn-test-request");
  const btnTestDone = document.getElementById("btn-test-done");
  const btnTestPoke = document.getElementById("btn-test-poke");
  const btnResetPos = document.getElementById("btn-reset-pos");

  const stHook = document.getElementById("st-hook");
  const stMatcher = document.getElementById("st-matcher");
  const stTimeout = document.getElementById("st-timeout");
  const stConflicts = document.getElementById("st-conflicts");
  const stConfigPath = document.getElementById("st-config-path");
  const stClaude = {
    hook: document.getElementById("st-claude-hook"),
    matcher: document.getElementById("st-claude-matcher"),
    timeout: document.getElementById("st-claude-timeout"),
    conflicts: document.getElementById("st-claude-conflicts"),
    path: document.getElementById("st-claude-path"),
  };

  const optHookDebug = document.getElementById("opt-hook-debug");
  const diagSummary = document.getElementById("diag-summary");
  const btnDiagRefresh = document.getElementById("btn-diag-refresh");
  const btnDiagClear = document.getElementById("btn-diag-clear");
  const diagLogList = document.getElementById("diag-log-list");
  const diagLogEmpty = document.getElementById("diag-log-empty");

  let saveFadeTimer = null;
  let currentRules = [];

  function flashSaved() {
    saveIndicator.classList.add("visible");
    if (saveFadeTimer) clearTimeout(saveFadeTimer);
    saveFadeTimer = setTimeout(() => {
      saveIndicator.classList.remove("visible");
    }, 1200);
  }

  function switchSection(sectionName) {
    for (const btn of navItems) {
      btn.classList.toggle("active", btn.dataset.section === sectionName);
    }
    for (const [name, panel] of Object.entries(panels)) {
      panel.classList.toggle("hidden", name !== sectionName);
    }
    if (sectionName === "status") {
      refreshHookDebug();
    }
  }

  function highlightPillGroup(key, value) {
    const group = document.querySelector(`.pill-group[data-key="${key}"]`);
    if (!group) return;
    const strVal = String(value);
    for (const btn of group.querySelectorAll(".pill-btn")) {
      btn.classList.toggle("active", btn.dataset.val === strVal);
    }
  }

  function formatTimeout(secs) {
    if (!secs) return "-";
    if (secs >= 3600 && secs % 3600 === 0) return `${secs / 3600}h (${secs}s)`;
    if (secs >= 60 && secs % 60 === 0) return `${secs / 60}m (${secs}s)`;
    return `${secs}s`;
  }

  function applyPayload(payload) {
    if (!payload || !payload.config) return;
    const cfg = payload.config;

    optAutostart.checked = Boolean(payload.autoStart);
    optDelegateOutside.checked = Boolean(cfg.delegate_outside_sandbox);
    optSoundEnabled.checked = cfg.sound_enabled !== false;
    optSoundDone.checked = Boolean(cfg.sound_on_done);
    optVolume.value = String(cfg.sound_volume ?? 35);
    optVolumeLabel.textContent = `${cfg.sound_volume ?? 35}%`;

    highlightPillGroup("doneHoldSecs", cfg.done_hold_secs);
    highlightPillGroup("workingWatchdogSecs", cfg.working_watchdog_secs);
    highlightPillGroup("thinkingWatchdogSecs", cfg.thinking_watchdog_secs);
    highlightPillGroup("mascotSize", cfg.mascot_size);

    currentRules = Array.isArray(cfg.allowlist_rules) ? cfg.allowlist_rules : [];
    renderRules();

    renderHookStatus(payload.hookStatus, {
      hook: stHook,
      matcher: stMatcher,
      timeout: stTimeout,
      conflicts: stConflicts,
    });
    renderHookStatus(payload.claudeHookStatus, stClaude);
    stConfigPath.textContent = payload.configPath || "-";
  }

  // Renders one agent's hook health card. All values go through textContent.
  function renderHookStatus(hs, els) {
    if (!hs) return;
    els.hook.className = "kv-val";
    if (hs.installed && hs.enabled) {
      els.hook.textContent = "Installed & Active";
      els.hook.classList.add("ok");
    } else if (hs.installed) {
      els.hook.textContent = "Installed (Disabled)";
      els.hook.classList.add("warn");
    } else {
      els.hook.textContent = "Not installed";
      els.hook.classList.add("warn");
    }
    els.matcher.textContent = hs.matcher || "-";
    els.timeout.textContent = formatTimeout(hs.timeoutSecs);
    els.conflicts.className = "kv-val";
    if (hs.conflictingHooks && hs.conflictingHooks.length > 0) {
      els.conflicts.textContent = hs.conflictingHooks.join(", ");
      els.conflicts.classList.add("warn");
    } else {
      els.conflicts.textContent = "None";
      els.conflicts.classList.add("ok");
    }
    if (els.path) {
      els.path.textContent = hs.hooksPath || "-";
    }
  }

  function renderRules() {
    rulesList.replaceChildren();
    rulesEmpty.classList.toggle("hidden", currentRules.length > 0);
    btnClearRules.disabled = currentRules.length === 0;

    for (const rule of currentRules) {
      const row = document.createElement("div");
      row.className = "rule-item";

      const switchLabel = document.createElement("label");
      switchLabel.className = "switch switch-sm";
      const toggle = document.createElement("input");
      toggle.type = "checkbox";
      toggle.checked = rule.enabled !== false;
      toggle.addEventListener("change", () => {
        const next = currentRules.map((r) =>
          r.id === rule.id ? { ...r, enabled: toggle.checked } : r
        );
        savePatch({ allowlistRules: next });
      });
      const slider = document.createElement("span");
      slider.className = "slider";
      switchLabel.appendChild(toggle);
      switchLabel.appendChild(slider);
      row.appendChild(switchLabel);

      const kindBadge = document.createElement("span");
      kindBadge.className = "rule-kind";
      kindBadge.textContent = rule.matchKind === "exact" ? "EXACT" : "PREFIX";
      row.appendChild(kindBadge);

      const patternEl = document.createElement("span");
      patternEl.className = "rule-pattern";
      patternEl.textContent = rule.pattern;
      row.appendChild(patternEl);

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "mini-btn mini-btn-danger";
      delBtn.textContent = "Delete";
      delBtn.addEventListener("click", () => {
        const next = currentRules.filter((r) => r.id !== rule.id);
        savePatch({ allowlistRules: next });
      });
      row.appendChild(delBtn);

      rulesList.appendChild(row);
    }
  }

  function addCustomRule() {
    const pattern = inpRulePattern.value.trim();
    if (!pattern) return;
    const matchKind = selRuleKind.value === "exact" ? "exact" : "prefix";
    const dup = currentRules.some(
      (r) => r.pattern.toLowerCase() === pattern.toLowerCase() && r.matchKind === matchKind
    );
    if (dup) {
      inpRulePattern.value = "";
      return;
    }
    const next = [
      ...currentRules,
      {
        id: `rule-${Date.now()}`,
        pattern,
        matchKind,
        enabled: true,
      },
    ];
    inpRulePattern.value = "";
    savePatch({ allowlistRules: next });
  }

  function formatDiagTime(tsMs) {
    if (!tsMs) return "--:--:--";
    const d = new Date(tsMs);
    const hh = String(d.getHours()).padStart(2, "0");
    const mm = String(d.getMinutes()).padStart(2, "0");
    const ss = String(d.getSeconds()).padStart(2, "0");
    return `${hh}:${mm}:${ss}`;
  }

  function formatBytes(bytes) {
    if (!bytes) return "0 B";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function renderHookDebugStatus(diag) {
    if (!diag) return;
    optHookDebug.checked = Boolean(diag.enabled);
    const entries = diag.entries || [];
    btnDiagClear.disabled = !diag.logExists;

    if (diag.logExists) {
      diagSummary.textContent = `Showing ${entries.length} of ${diag.totalLines} lines (${formatBytes(diag.logSizeBytes)})`;
    } else {
      diagSummary.textContent = diag.enabled
        ? "Logging enabled (waiting for next hook event)"
        : "Logging disabled";
    }

    // Strictly render untrusted hook diagnostics via textContent (never innerHTML).
    diagLogList.replaceChildren();
    diagLogEmpty.classList.toggle("hidden", entries.length > 0);
    for (const entry of entries) {
      const row = document.createElement("div");
      row.className = "diag-entry";

      const head = document.createElement("div");
      head.className = "diag-entry-head";

      const tsEl = document.createElement("span");
      tsEl.className = "diag-ts";
      tsEl.textContent = formatDiagTime(entry.tsUnixMs);
      head.appendChild(tsEl);

      const evEl = document.createElement("span");
      evEl.className = "diag-event";
      evEl.textContent = entry.event || "unknown";
      head.appendChild(evEl);

      const msEl = document.createElement("span");
      msEl.className = "diag-elapsed";
      msEl.textContent = `${entry.elapsedMs ?? 0}ms`;
      head.appendChild(msEl);

      row.appendChild(head);

      const outcomeEl = document.createElement("div");
      outcomeEl.className = "diag-line";
      outcomeEl.textContent = `outcome: ${entry.outcome || "-"}`;
      row.appendChild(outcomeEl);

      const outEl = document.createElement("div");
      outEl.className = "diag-line diag-stdout";
      outEl.textContent = `stdout: ${entry.stdoutJson || "-"}`;
      row.appendChild(outEl);

      diagLogList.appendChild(row);
    }
  }

  async function refreshHookDebug() {
    try {
      const diag = await invoke("get_hook_debug_status", { limit: 15 });
      renderHookDebugStatus(diag);
    } catch (err) {
      console.error("Failed to load hook diagnostics:", err);
    }
  }

  async function savePatch(patch) {
    try {
      const updated = await invoke("update_user_config", { patch });
      applyPayload(updated);
      flashSaved();
    } catch (err) {
      console.error("Failed to save settings:", err);
    }
  }

  for (const btn of navItems) {
    btn.addEventListener("click", () => switchSection(btn.dataset.section));
  }

  btnClose.addEventListener("click", () => {
    invoke("hide_settings").catch((err) => console.error(err));
  });
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      invoke("hide_settings").catch((err) => console.error(err));
    }
  });

  optAutostart.addEventListener("change", () => {
    savePatch({ autoStart: optAutostart.checked });
  });
  optDelegateOutside.addEventListener("change", () => {
    savePatch({ delegateOutsideSandbox: optDelegateOutside.checked });
  });
  btnAddPresets.addEventListener("click", async () => {
    try {
      const updated = await invoke("add_recommended_rules");
      applyPayload(updated);
      flashSaved();
    } catch (err) {
      console.error("Failed to add preset rules:", err);
    }
  });
  btnClearRules.addEventListener("click", () => {
    savePatch({ allowlistRules: [] });
  });
  btnAddRule.addEventListener("click", addCustomRule);
  inpRulePattern.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      addCustomRule();
    }
  });
  optSoundEnabled.addEventListener("change", () => {
    savePatch({ soundEnabled: optSoundEnabled.checked });
  });
  optSoundDone.addEventListener("change", () => {
    savePatch({ soundOnDone: optSoundDone.checked });
  });
  optVolume.addEventListener("input", () => {
    optVolumeLabel.textContent = `${optVolume.value}%`;
  });
  optVolume.addEventListener("change", () => {
    savePatch({ soundVolume: Number(optVolume.value) });
  });

  for (const group of document.querySelectorAll(".pill-group")) {
    const key = group.dataset.key;
    for (const btn of group.querySelectorAll(".pill-btn")) {
      btn.addEventListener("click", () => {
        savePatch({ [key]: Number(btn.dataset.val) });
      });
    }
  }

  btnTestRequest.addEventListener("click", () => {
    invoke("preview_sound", { cue: "preview:request" }).catch((err) => console.error(err));
  });
  btnTestDone.addEventListener("click", () => {
    invoke("preview_sound", { cue: "preview:done" }).catch((err) => console.error(err));
  });
  btnTestPoke.addEventListener("click", () => {
    invoke("preview_sound", { cue: "preview:poke" }).catch((err) => console.error(err));
  });
  btnResetPos.addEventListener("click", () => {
    invoke("reset_mascot_position_cmd")
      .then(() => flashSaved())
      .catch((err) => console.error(err));
  });

  optHookDebug.addEventListener("change", async () => {
    try {
      const diag = await invoke("set_hook_debug_enabled", {
        enabled: optHookDebug.checked,
        limit: 15,
      });
      renderHookDebugStatus(diag);
      flashSaved();
    } catch (err) {
      console.error("Failed to toggle hook debug logging:", err);
      refreshHookDebug();
    }
  });

  btnDiagRefresh.addEventListener("click", () => {
    refreshHookDebug();
  });

  btnDiagClear.addEventListener("click", async () => {
    try {
      const diag = await invoke("clear_hook_debug_log", { limit: 15 });
      renderHookDebugStatus(diag);
      flashSaved();
    } catch (err) {
      console.error("Failed to clear hook debug log:", err);
    }
  });

  async function init() {
    await listen("config-updated", (event) => {
      applyPayload(event.payload);
      refreshHookDebug();
    });
    const [initial, diag] = await Promise.all([
      invoke("get_user_config"),
      invoke("get_hook_debug_status", { limit: 15 }),
    ]);
    applyPayload(initial);
    renderHookDebugStatus(diag);
  }

  init().catch((err) => console.error("Settings init failed:", err));
})();
