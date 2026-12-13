(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const cardShell = document.getElementById("card-shell");
  const workingShimmer = document.getElementById("working-shimmer");
  const brandTitle = document.getElementById("brand-title");
  const statusPill = document.getElementById("status-pill");
  const btnMute = document.getElementById("btn-mute");
  const iconSoundOn = document.getElementById("icon-sound-on");
  const iconSoundOff = document.getElementById("icon-sound-off");
  const btnSettings = document.getElementById("btn-settings");
  const btnClose = document.getElementById("btn-close");

  const statusView = document.getElementById("status-view");
  const statusTitle = document.getElementById("status-title");
  const statusTimer = document.getElementById("status-timer");
  const btnOpenAgent = document.getElementById("btn-open-agent");
  const statusSub = document.getElementById("status-sub");

  const tabRecent = document.getElementById("tab-recent");
  const tabGrants = document.getElementById("tab-grants");
  const tabRecentCount = document.getElementById("tab-recent-count");
  const tabGrantsCount = document.getElementById("tab-grants-count");
  const btnRevokeAll = document.getElementById("btn-revoke-all");
  const panelRecent = document.getElementById("panel-recent");
  const panelGrants = document.getElementById("panel-grants");
  const recentList = document.getElementById("recent-list");
  const recentEmpty = document.getElementById("recent-empty");
  const grantsList = document.getElementById("grants-list");
  const grantsEmpty = document.getElementById("grants-empty");

  const requestView = document.getElementById("request-view");
  const alertTitle = requestView.querySelector(".alert-title");
  const riskBanner = document.getElementById("risk-banner");
  const riskLevel = document.getElementById("risk-level");
  const riskTags = document.getElementById("risk-tags");
  const hostConfirmNotice = document.getElementById("host-confirm-notice");
  const explanationBlock = document.getElementById("explanation-block");
  const fieldExplanation = document.getElementById("field-explanation");
  const fieldWorkingDir = document.getElementById("field-working-dir");
  const fieldCommand = document.getElementById("field-command");
  const btnCopy = document.getElementById("btn-copy");

  const btnApprove = document.getElementById("btn-approve");
  const btnSession = document.getElementById("btn-session");
  const btnHandoff = document.getElementById("btn-handoff");
  const btnDeny = document.getElementById("btn-deny");

  const footerHint = document.getElementById("footer-hint");
  const footerMeta = document.getElementById("footer-meta");

  let activeQueueId = null;
  let currentCommand = "";
  let latestSnapshot = { pendingCount: 0, current: null };
  let delegateOutsideSandbox = false;
  let busy = false;
  let copyTimer = null;
  let activeTab = "recent";
  let expandedHistoryIds = new Set();
  let latestStatus = {
    state: "idle",
    detail: null,
    agent: null,
    sessionId: null,
    sinceUnixMs: null,
    canFocusAgent: false,
    focusAgentLabel: null,
  };
  let latestActivity = { history: [], grants: [] };

  const STATE_META = {
    idle: {
      pill: "IDLE",
      title: "No active task",
      sub: "Commands and session grants appear below. Incoming requests open automatically.",
      hint: "Click Glowy to toggle this card",
    },
    thinking: {
      pill: "THINKING",
      title: "Thinking on next step...",
      sub: "The agent is analyzing context and planning its next action.",
      hint: "Agent active",
    },
    working: {
      pill: "WORKING",
      title: "Running command...",
      sub: "Waiting for the approved tool execution to finish.",
      hint: "Execution in progress",
    },
    request: {
      pill: "PERMISSION REQUEST",
      title: "Command approval required",
      sub: "",
      hint: "Press Alt+Y to approve, Alt+N to deny",
    },
    done: {
      pill: "DONE",
      title: "Task completed",
      sub: "The agent finished its current turn.",
      hint: "Returning to idle automatically",
    },
  };

  function setButtonsDisabled(disabled) {
    btnApprove.disabled = disabled;
    btnSession.disabled = disabled;
    btnHandoff.disabled = disabled;
    btnDeny.disabled = disabled;
  }

  function formatDuration(sinceMs) {
    if (!sinceMs) return "";
    const secs = Math.max(0, Math.floor((Date.now() - sinceMs) / 1000));
    const mins = Math.floor(secs / 60);
    const rem = secs % 60;
    if (mins === 0) return `${rem}s`;
    const hrs = Math.floor(mins / 60);
    const remMins = mins % 60;
    if (hrs > 0) return `${hrs}h ${remMins}m`;
    return `${mins}m ${String(rem).padStart(2, "0")}s`;
  }

  function formatClock(tsMs) {
    if (!tsMs) return "";
    const d = new Date(tsMs);
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }

  function updateLiveTimer() {
    if (activeQueueId !== null) return;
    const st = latestStatus.state || "idle";
    if ((st === "working" || st === "thinking") && latestStatus.sinceUnixMs) {
      statusTimer.textContent = formatDuration(latestStatus.sinceUnixMs);
      statusTimer.classList.remove("hidden");
    } else {
      statusTimer.textContent = "";
      statusTimer.classList.add("hidden");
    }
  }

  function applyUserConfig(cfgPayload) {
    const enabled = cfgPayload && cfgPayload.config ? cfgPayload.config.sound_enabled !== false : true;
    iconSoundOn.classList.toggle("hidden", !enabled);
    iconSoundOff.classList.toggle("hidden", enabled);
    btnMute.classList.toggle("muted", !enabled);
    btnMute.title = enabled ? "Mute sounds" : "Unmute sounds";

    const nextDelegate = Boolean(
      cfgPayload && cfgPayload.config && cfgPayload.config.delegate_outside_sandbox
    );
    if (nextDelegate !== delegateOutsideSandbox) {
      delegateOutsideSandbox = nextDelegate;
      if (activeQueueId !== null) {
        renderSnapshot(latestSnapshot);
      }
    }
  }

  function setActiveTab(tab) {
    activeTab = tab;
    const isRecent = tab === "recent";
    tabRecent.classList.toggle("active", isRecent);
    tabRecent.setAttribute("aria-selected", String(isRecent));
    tabGrants.classList.toggle("active", !isRecent);
    tabGrants.setAttribute("aria-selected", String(!isRecent));
    panelRecent.classList.toggle("hidden", !isRecent);
    panelGrants.classList.toggle("hidden", isRecent);
    btnRevokeAll.classList.toggle("hidden", isRecent || (latestActivity.grants || []).length === 0);
  }

  function outcomeMeta(outcome) {
    switch (outcome) {
      case "approved":
        return { label: "Approved", cls: "cc-badge-ok" };
      case "approved_session":
        return { label: "Session", cls: "cc-badge-session" };
      case "auto_session":
        return { label: "Auto", cls: "cc-badge-session" };
      case "auto_rule":
        return { label: "Rule", cls: "cc-badge-session" };
      case "denied":
        return { label: "Denied", cls: "cc-badge-deny" };
      case "handoff":
        return { label: "Handoff", cls: "cc-badge-host" };
      default:
        return { label: outcome || "Done", cls: "cc-badge-ok" };
    }
  }

  function renderActivity(activity) {
    latestActivity = activity || { history: [], grants: [] };
    const history = latestActivity.history || [];
    const grants = latestActivity.grants || [];

    tabRecentCount.textContent = String(history.length);
    tabGrantsCount.textContent = String(grants.length);
    btnRevokeAll.classList.toggle("hidden", activeTab !== "grants" || grants.length === 0);

    // Render Recent history strictly via textContent.
    recentList.replaceChildren();
    recentEmpty.classList.toggle("hidden", history.length > 0);
    for (const item of history) {
      const card = document.createElement("div");
      card.className = "cc-item";

      const head = document.createElement("div");
      head.className = "cc-item-head";

      const meta = outcomeMeta(item.outcome);
      const badge = document.createElement("span");
      badge.className = `cc-badge ${meta.cls}`;
      badge.textContent = meta.label;
      head.appendChild(badge);

      if (item.bypassSandbox) {
        const hostBadge = document.createElement("span");
        hostBadge.className = "cc-badge cc-badge-host";
        hostBadge.textContent = "Host";
        head.appendChild(hostBadge);
      }

      const preview = document.createElement("span");
      preview.className = "cc-cmd-preview";
      preview.textContent = item.command;
      head.appendChild(preview);

      const time = document.createElement("span");
      time.className = "cc-time";
      time.textContent = formatClock(item.timestampUnixMs);
      head.appendChild(time);

      card.appendChild(head);

      const expanded = expandedHistoryIds.has(item.id);
      const body = document.createElement("div");
      body.className = expanded ? "cc-item-body" : "cc-item-body hidden";

      const dirEl = document.createElement("div");
      dirEl.className = "cc-item-dir";
      dirEl.textContent = `Dir: ${item.workingDir}`;
      body.appendChild(dirEl);

      const cmdFull = document.createElement("pre");
      cmdFull.className = "cc-item-cmd-full";
      cmdFull.textContent = item.command;
      body.appendChild(cmdFull);

      const actions = document.createElement("div");
      actions.className = "cc-item-actions";
      const copyOne = document.createElement("button");
      copyOne.type = "button";
      copyOne.className = "cc-mini-btn";
      copyOne.textContent = "Copy";
      copyOne.addEventListener("click", async (e) => {
        e.stopPropagation();
        try {
          await navigator.clipboard.writeText(item.command);
          copyOne.textContent = "Copied";
          setTimeout(() => {
            copyOne.textContent = "Copy";
          }, 1100);
        } catch (err) {
          console.error("Copy failed:", err);
        }
      });
      actions.appendChild(copyOne);
      body.appendChild(actions);

      head.addEventListener("click", () => {
        if (expandedHistoryIds.has(item.id)) {
          expandedHistoryIds.delete(item.id);
          body.classList.add("hidden");
        } else {
          expandedHistoryIds.add(item.id);
          body.classList.remove("hidden");
        }
      });

      card.appendChild(body);
      recentList.appendChild(card);
    }

    // Render active Alt+S session grants strictly via textContent.
    grantsList.replaceChildren();
    grantsEmpty.classList.toggle("hidden", grants.length > 0);
    for (const grant of grants) {
      const card = document.createElement("div");
      card.className = "cc-item";

      const head = document.createElement("div");
      head.className = "cc-item-head";

      const badge = document.createElement("span");
      badge.className = "cc-badge cc-badge-session";
      badge.textContent = "Alt+S";
      head.appendChild(badge);

      if (grant.bypass_sandbox) {
        const hostBadge = document.createElement("span");
        hostBadge.className = "cc-badge cc-badge-host";
        hostBadge.textContent = "Host";
        head.appendChild(hostBadge);
      }

      const preview = document.createElement("span");
      preview.className = "cc-cmd-preview";
      preview.textContent = grant.command;
      head.appendChild(preview);

      const revokeBtn = document.createElement("button");
      revokeBtn.type = "button";
      revokeBtn.className = "cc-mini-btn cc-mini-btn-danger";
      revokeBtn.textContent = "Revoke";
      revokeBtn.addEventListener("click", async (e) => {
        e.stopPropagation();
        try {
          const next = await invoke("revoke_session_grant", { grant });
          renderActivity(next);
        } catch (err) {
          console.error("Failed to revoke grant:", err);
        }
      });
      head.appendChild(revokeBtn);

      card.appendChild(head);

      const dirEl = document.createElement("div");
      dirEl.className = "cc-item-dir";
      dirEl.textContent = `${grant.working_dir} (${grant.session_id})`;
      card.appendChild(dirEl);

      grantsList.appendChild(card);
    }
  }

  function applyIdleStatusView() {
    if (activeQueueId !== null) return;
    const st = latestStatus.state || "idle";
    const info = STATE_META[st] || STATE_META.idle;
    const agentName = latestStatus.agent || latestStatus.focusAgentLabel || null;

    cardShell.dataset.state = st;
    workingShimmer.classList.toggle("hidden", st !== "working");
    brandTitle.textContent = agentName
      ? `Glowy \u2022 ${agentName} Gatekeeper`
      : "Glowy \u2022 AI Agent Gatekeeper";
    statusPill.textContent = info.pill;
    statusTitle.textContent = info.title;
    statusSub.textContent = latestStatus.detail || info.sub;
    footerHint.textContent = info.hint;
    footerMeta.textContent = latestStatus.sessionId || "";

    if (latestStatus.canFocusAgent && latestStatus.focusAgentLabel) {
      btnOpenAgent.textContent = `Open ${latestStatus.focusAgentLabel}`;
      btnOpenAgent.classList.remove("hidden");
    } else {
      btnOpenAgent.classList.add("hidden");
    }

    updateLiveTimer();
  }

  function renderSnapshot(snapshot) {
    latestSnapshot = snapshot || { pendingCount: 0, current: null };
    const count = latestSnapshot.pendingCount || 0;
    const current = latestSnapshot.current || null;

    if (!current || count === 0) {
      activeQueueId = null;
      currentCommand = "";
      requestView.classList.add("hidden");
      statusView.classList.remove("hidden");
      applyIdleStatusView();
      return;
    }

    activeQueueId = current.queueId;
    currentCommand = current.command;

    cardShell.dataset.state = "request";
    workingShimmer.classList.add("hidden");

    // Strictly use textContent (never innerHTML) so untrusted commands stay plain text.
    brandTitle.textContent = `Glowy \u2022 ${current.agent} Gatekeeper`;
    statusPill.textContent =
      count === 1 ? "PERMISSION REQUEST" : `PERMISSION REQUEST (${count})`;
    alertTitle.textContent =
      current.toolName && current.toolName !== "run_command"
        ? `Tool approval required (${current.toolName})`
        : "Command approval required";

    fieldWorkingDir.textContent = current.workingDir;
    fieldCommand.textContent = current.command;

    if (current.risk && current.risk.tags && current.risk.tags.length > 0) {
      const isHigh = current.risk.level === "high";
      riskBanner.dataset.level = isHigh ? "high" : "medium";
      riskLevel.textContent = isHigh ? "HIGH RISK" : "CAUTION";
      riskTags.textContent = current.risk.tags.join(" \u2022 ");
      riskBanner.classList.remove("hidden");
    } else {
      riskBanner.classList.add("hidden");
      riskTags.textContent = "";
    }

    const useHandoff = Boolean(current.bypassSandbox && delegateOutsideSandbox);
    const targetAgent = current.agent || "the agent";

    if (current.bypassSandbox) {
      hostConfirmNotice.textContent = useHandoff
        ? `Outside sandbox: Glowy will hand this request off to ${targetAgent} (force_ask) and bring it to the foreground for native confirmation.`
        : `Outside sandbox: if this command modifies protected files outside the workspace, ${targetAgent} may still show a native confirmation prompt after approval.`;
      hostConfirmNotice.classList.remove("hidden");
    } else {
      hostConfirmNotice.textContent = "";
      hostConfirmNotice.classList.add("hidden");
    }

    if (useHandoff) {
      btnApprove.classList.add("hidden");
      btnSession.classList.add("hidden");
      btnHandoff.textContent = `Open ${targetAgent} (Alt+Y)`;
      btnHandoff.classList.remove("hidden");
      footerHint.textContent = `Press Alt+Y to open ${targetAgent}, Alt+N to deny`;
    } else {
      btnApprove.classList.remove("hidden");
      btnSession.classList.remove("hidden");
      btnHandoff.classList.add("hidden");
      footerHint.textContent = STATE_META.request.hint;
    }

    if (current.explanation) {
      fieldExplanation.textContent = current.explanation;
      explanationBlock.classList.remove("hidden");
    } else {
      fieldExplanation.textContent = "";
      explanationBlock.classList.add("hidden");
    }

    footerMeta.textContent = current.sessionId;

    statusView.classList.add("hidden");
    requestView.classList.remove("hidden");
    setButtonsDisabled(false);
  }

  async function sendDecision(action) {
    if (activeQueueId === null || busy) return;
    busy = true;
    setButtonsDisabled(true);
    try {
      const nextSnapshot = await invoke("respond_request", {
        queueId: activeQueueId,
        action,
      });
      renderSnapshot(nextSnapshot);
    } catch (err) {
      console.error("Failed to send decision:", err);
      setButtonsDisabled(false);
    } finally {
      busy = false;
    }
  }

  btnApprove.addEventListener("click", () => sendDecision("approve"));
  btnSession.addEventListener("click", () => sendDecision("approve_session"));
  btnHandoff.addEventListener("click", () => sendDecision("handoff"));
  btnDeny.addEventListener("click", () => sendDecision("deny"));
  btnClose.addEventListener("click", () => {
    invoke("hide_card").catch((err) => console.error("Failed to hide card:", err));
  });
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && activeQueueId === null) {
      invoke("hide_card").catch((err) => console.error("Failed to hide card:", err));
    }
  });
  btnMute.addEventListener("click", async () => {
    try {
      const payload = await invoke("toggle_mute");
      applyUserConfig(payload);
    } catch (err) {
      console.error("Failed to toggle mute:", err);
    }
  });
  btnSettings.addEventListener("click", () => {
    invoke("open_settings").catch((err) => console.error("Failed to open settings:", err));
  });
  btnOpenAgent.addEventListener("click", async () => {
    try {
      await invoke("focus_agent");
      if (activeQueueId === null) {
        await invoke("hide_card");
      }
    } catch (err) {
      console.error("Failed to focus agent window:", err);
    }
  });

  tabRecent.addEventListener("click", () => setActiveTab("recent"));
  tabGrants.addEventListener("click", () => setActiveTab("grants"));
  btnRevokeAll.addEventListener("click", async () => {
    try {
      const next = await invoke("clear_session_grants");
      renderActivity(next);
    } catch (err) {
      console.error("Failed to clear grants:", err);
    }
  });

  btnCopy.addEventListener("click", async () => {
    if (!currentCommand) return;
    try {
      await navigator.clipboard.writeText(currentCommand);
      btnCopy.textContent = "Copied";
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        btnCopy.textContent = "Copy";
      }, 1200);
    } catch (err) {
      console.error("Copy failed:", err);
    }
  });

  setInterval(updateLiveTimer, 1000);

  async function init() {
    await listen("queue-updated", (event) => {
      renderSnapshot(event.payload);
    });
    await listen("activity-updated", (event) => {
      renderActivity(event.payload);
    });
    await listen("mascot-state", (event) => {
      if (event.payload) {
        latestStatus = event.payload;
        applyIdleStatusView();
      }
    });
    await listen("config-updated", (event) => {
      applyUserConfig(event.payload);
    });

    const [initialQueue, initialStatus, initialActivity, initialConfig] = await Promise.all([
      invoke("get_queue_state"),
      invoke("get_mascot_state"),
      invoke("get_activity_snapshot"),
      invoke("get_user_config"),
    ]);
    if (initialStatus) {
      latestStatus = initialStatus;
    }
    applyUserConfig(initialConfig);
    renderActivity(initialActivity);
    renderSnapshot(initialQueue);
  }

  init().catch((err) => console.error("Glowy UI init failed:", err));
})();
