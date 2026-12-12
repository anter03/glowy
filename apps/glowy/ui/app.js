(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const cardShell = document.getElementById("card-shell");
  const workingShimmer = document.getElementById("working-shimmer");
  const brandTitle = document.getElementById("brand-title");
  const statusPill = document.getElementById("status-pill");
  const btnClose = document.getElementById("btn-close");

  const statusView = document.getElementById("status-view");
  const statusTitle = document.getElementById("status-title");
  const statusSub = document.getElementById("status-sub");

  const requestView = document.getElementById("request-view");
  const alertTitle = requestView.querySelector(".alert-title");
  const explanationBlock = document.getElementById("explanation-block");
  const fieldExplanation = document.getElementById("field-explanation");
  const fieldWorkingDir = document.getElementById("field-working-dir");
  const fieldCommand = document.getElementById("field-command");
  const btnCopy = document.getElementById("btn-copy");

  const btnApprove = document.getElementById("btn-approve");
  const btnSession = document.getElementById("btn-session");
  const btnDeny = document.getElementById("btn-deny");

  const footerHint = document.getElementById("footer-hint");
  const footerMeta = document.getElementById("footer-meta");

  let activeQueueId = null;
  let currentCommand = "";
  let busy = false;
  let copyTimer = null;
  let latestStatus = { state: "idle", detail: null, agent: null, sessionId: null };

  const STATE_META = {
    idle: {
      pill: "IDLE",
      title: "No active task",
      sub: "When Antigravity wants to execute a command, the full command and working directory will appear here automatically.",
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
    btnDeny.disabled = disabled;
  }

  function applyIdleStatusView() {
    if (activeQueueId !== null) return;
    const st = latestStatus.state || "idle";
    const info = STATE_META[st] || STATE_META.idle;
    const agentName = latestStatus.agent || "Antigravity";

    cardShell.dataset.state = st;
    workingShimmer.classList.toggle("hidden", st !== "working");
    brandTitle.textContent = `Glowy \u2022 ${agentName} Gatekeeper`;
    statusPill.textContent = info.pill;
    statusTitle.textContent = info.title;
    statusSub.textContent = latestStatus.detail || info.sub;
    footerHint.textContent = info.hint;
    footerMeta.textContent = latestStatus.sessionId || "";
  }

  function renderSnapshot(snapshot) {
    const count = snapshot.pendingCount || 0;
    const current = snapshot.current || null;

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

    if (current.explanation) {
      fieldExplanation.textContent = current.explanation;
      explanationBlock.classList.remove("hidden");
    } else {
      fieldExplanation.textContent = "";
      explanationBlock.classList.add("hidden");
    }

    footerHint.textContent = STATE_META.request.hint;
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
  btnDeny.addEventListener("click", () => sendDecision("deny"));
  btnClose.addEventListener("click", () => {
    invoke("hide_card").catch((err) => console.error("Failed to hide card:", err));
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

  async function init() {
    await listen("queue-updated", (event) => {
      renderSnapshot(event.payload);
    });
    await listen("mascot-state", (event) => {
      if (event.payload) {
        latestStatus = event.payload;
        applyIdleStatusView();
      }
    });
    const [initialQueue, initialStatus] = await Promise.all([
      invoke("get_queue_state"),
      invoke("get_mascot_state"),
    ]);
    if (initialStatus) {
      latestStatus = initialStatus;
    }
    renderSnapshot(initialQueue);
  }

  init().catch((err) => console.error("Glowy UI init failed:", err));
})();
