(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const statusDot = document.getElementById("status-dot");
  const queueBadge = document.getElementById("queue-badge");
  const emptyState = document.getElementById("empty-state");
  const emptyTitle = emptyState.querySelector(".empty-title");
  const emptySub = emptyState.querySelector(".empty-sub");
  const requestCard = document.getElementById("request-card");

  const metaAgent = document.getElementById("meta-agent");
  const metaSession = document.getElementById("meta-session");
  const explanationBlock = document.getElementById("explanation-block");
  const fieldExplanation = document.getElementById("field-explanation");
  const fieldWorkingDir = document.getElementById("field-working-dir");
  const fieldCommand = document.getElementById("field-command");

  const btnApprove = document.getElementById("btn-approve");
  const btnSession = document.getElementById("btn-session");
  const btnDeny = document.getElementById("btn-deny");
  const btnClose = document.getElementById("btn-close");

  let activeQueueId = null;
  let busy = false;
  let latestStatus = { state: "idle", detail: null, agent: null };

  const STATE_LABELS = {
    idle: { badge: "Idle", title: "No active requests", sub: "When Antigravity wants to run a command, the full command and working directory will appear here automatically." },
    thinking: { badge: "Thinking", title: "Agent is thinking...", sub: "Analyzing the next step." },
    working: { badge: "Working", title: "Command running...", sub: "Waiting for the current tool execution to finish." },
    request: { badge: "Request", title: "Approval required", sub: "" },
    done: { badge: "Done", title: "Task completed", sub: "The agent finished its turn." },
  };

  function setButtonsDisabled(disabled) {
    btnApprove.disabled = disabled;
    btnSession.disabled = disabled;
    btnDeny.disabled = disabled;
  }

  function applyStatusToIdleView() {
    if (activeQueueId !== null) return;
    const st = latestStatus.state || "idle";
    const info = STATE_LABELS[st] || STATE_LABELS.idle;
    statusDot.dataset.state = st;
    queueBadge.textContent = info.badge;
    emptyTitle.textContent = latestStatus.agent ? `${latestStatus.agent} — ${info.title}` : info.title;
    emptySub.textContent = latestStatus.detail || info.sub;
  }

  function renderSnapshot(snapshot) {
    const count = snapshot.pendingCount || 0;
    const current = snapshot.current || null;

    if (!current || count === 0) {
      activeQueueId = null;
      requestCard.classList.add("hidden");
      emptyState.classList.remove("hidden");
      applyStatusToIdleView();
      return;
    }

    activeQueueId = current.queueId;
    statusDot.dataset.state = "request";
    queueBadge.textContent = count === 1 ? "1 pending" : `1 of ${count} pending`;

    // Strictly use textContent (never innerHTML) so commands stay plain text.
    metaAgent.textContent = current.agent;
    metaSession.textContent = `Session: ${current.sessionId}`;
    fieldWorkingDir.textContent = current.workingDir;
    fieldCommand.textContent = current.command;

    if (current.explanation) {
      fieldExplanation.textContent = current.explanation;
      explanationBlock.classList.remove("hidden");
    } else {
      fieldExplanation.textContent = "";
      explanationBlock.classList.add("hidden");
    }

    emptyState.classList.add("hidden");
    requestCard.classList.remove("hidden");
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

  async function init() {
    await listen("queue-updated", (event) => {
      renderSnapshot(event.payload);
    });
    await listen("mascot-state", (event) => {
      if (event.payload) {
        latestStatus = event.payload;
        applyStatusToIdleView();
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
