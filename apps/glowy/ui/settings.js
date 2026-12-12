(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const btnClose = document.getElementById("btn-close-settings");
  const saveIndicator = document.getElementById("save-indicator");
  const navItems = Array.from(document.querySelectorAll(".nav-item"));
  const panels = {
    general: document.getElementById("sec-general"),
    sounds: document.getElementById("sec-sounds"),
    appearance: document.getElementById("sec-appearance"),
    status: document.getElementById("sec-status"),
  };

  const optAutostart = document.getElementById("opt-autostart");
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

  let saveFadeTimer = null;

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
    optSoundEnabled.checked = cfg.sound_enabled !== false;
    optSoundDone.checked = Boolean(cfg.sound_on_done);
    optVolume.value = String(cfg.sound_volume ?? 35);
    optVolumeLabel.textContent = `${cfg.sound_volume ?? 35}%`;

    highlightPillGroup("doneHoldSecs", cfg.done_hold_secs);
    highlightPillGroup("workingWatchdogSecs", cfg.working_watchdog_secs);
    highlightPillGroup("thinkingWatchdogSecs", cfg.thinking_watchdog_secs);
    highlightPillGroup("mascotSize", cfg.mascot_size);

    const hs = payload.hookStatus;
    if (hs) {
      stHook.className = "kv-val";
      if (hs.installed && hs.enabled) {
        stHook.textContent = "Installed & Active";
        stHook.classList.add("ok");
      } else if (hs.installed) {
        stHook.textContent = "Installed (Disabled)";
        stHook.classList.add("warn");
      } else {
        stHook.textContent = "Not installed";
        stHook.classList.add("warn");
      }
      stMatcher.textContent = hs.matcher || "-";
      stTimeout.textContent = formatTimeout(hs.timeoutSecs);
      stConflicts.className = "kv-val";
      if (hs.conflictingHooks && hs.conflictingHooks.length > 0) {
        stConflicts.textContent = hs.conflictingHooks.join(", ");
        stConflicts.classList.add("warn");
      } else {
        stConflicts.textContent = "None";
        stConflicts.classList.add("ok");
      }
    }
    stConfigPath.textContent = payload.configPath || "-";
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

  async function init() {
    await listen("config-updated", (event) => {
      applyPayload(event.payload);
    });
    const initial = await invoke("get_user_config");
    applyPayload(initial);
  }

  init().catch((err) => console.error("Settings init failed:", err));
})();
