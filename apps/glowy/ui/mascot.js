(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const root = document.getElementById("mascot-root");
  const mascot = window.GlowyMascotComponent.mount(root);

  const DRAG_THRESHOLD_PX = 4;
  const POKE_WINDOW_MS = 900;
  const POKE_CLICKS_NEEDED = 3;

  let pointerDown = false;
  let activePointerId = null;
  let startedDrag = false;
  let dragInvokeInFlight = false;
  let downX = 0;
  let downY = 0;
  let recentClickTimes = [];
  let currentDoneHoldSecs = 5;
  let canFocusAgent = false;
  let focusAgentLabel = null;

  function updateTooltip(status) {
    if (!status || !status.state) {
      root.title = "Glowy — Idle (click to open Control Center, right-click for menu)";
      return;
    }
    canFocusAgent = Boolean(status.canFocusAgent);
    focusAgentLabel = status.focusAgentLabel || null;
    const label = status.state.charAt(0).toUpperCase() + status.state.slice(1);
    const detail = status.detail ? ` — ${status.detail}` : "";
    const doneHint =
      status.state === "done" && canFocusAgent && focusAgentLabel
        ? ` (click to open ${focusAgentLabel})`
        : "";
    root.title = `Glowy · ${label}${detail}${doneHint}`;
  }

  root.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    pointerDown = true;
    activePointerId = e.pointerId;
    startedDrag = false;
    dragInvokeInFlight = false;
    downX = e.screenX;
    downY = e.screenY;
    try {
      root.setPointerCapture(e.pointerId);
    } catch (_) {
      // Ignore if pointer capture is unavailable.
    }
  });

  root.addEventListener("pointermove", (e) => {
    if (!pointerDown || e.pointerId !== activePointerId) return;
    if (!startedDrag) {
      const dx = e.screenX - downX;
      const dy = e.screenY - downY;
      if (Math.hypot(dx, dy) >= DRAG_THRESHOLD_PX) {
        startedDrag = true;
        dragInvokeInFlight = true;
        invoke("begin_mascot_drag")
          .catch((err) => console.error("Failed to begin drag:", err))
          .finally(() => {
            dragInvokeInFlight = false;
          });
      }
      return;
    }
    if (dragInvokeInFlight) return;
    dragInvokeInFlight = true;
    invoke("move_mascot_drag")
      .catch(() => {})
      .finally(() => {
        dragInvokeInFlight = false;
      });
  });

  function finishPointerInteraction(e, allowClickAction) {
    if (!pointerDown || (activePointerId !== null && e.pointerId !== activePointerId)) {
      return;
    }
    const wasDrag = startedDrag;
    pointerDown = false;
    startedDrag = false;
    activePointerId = null;
    try {
      if (root.hasPointerCapture(e.pointerId)) {
        root.releasePointerCapture(e.pointerId);
      }
    } catch (_) {}

    if (wasDrag) {
      invoke("end_mascot_drag").catch(() => {});
      return;
    }
    if (!allowClickAction || e.button !== 0) {
      return;
    }

    mascot.triggerSquish();

    // Track rapid pokes for the playful spark-puff reaction (works in all 5 states).
    const now = Date.now();
    recentClickTimes = recentClickTimes.filter((t) => now - t <= POKE_WINDOW_MS);
    recentClickTimes.push(now);

    if (recentClickTimes.length >= POKE_CLICKS_NEEDED) {
      recentClickTimes = [];
      if (mascot.triggerPokeSparks()) {
        if (window.GlowySound) {
          window.GlowySound.play("poke");
        }
        return;
      }
    }

    // Option B UX: clicking Glowy in Done (green) state immediately dismisses Done
    // and brings the active agent window to the foreground (falls back to Control Center
    // if no host window can be focused).
    if (mascot.getState() === "done") {
      invoke("dismiss_done").catch((err) =>
        console.error("Failed to dismiss done:", err)
      );
      if (canFocusAgent) {
        invoke("focus_agent")
          .then((focused) => {
            if (!focused) {
              return invoke("toggle_card");
            }
          })
          .catch((err) => {
            console.error("Failed to focus agent:", err);
            invoke("toggle_card").catch(() => {});
          });
        return;
      }
    }

    invoke("toggle_card").catch((err) =>
      console.error("Failed to toggle card:", err)
    );
  }

  root.addEventListener("pointerup", (e) => finishPointerInteraction(e, true));
  root.addEventListener("pointercancel", (e) => finishPointerInteraction(e, false));

  root.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    invoke("show_mascot_menu").catch((err) =>
      console.error("Failed to open context menu:", err)
    );
  });

  function applyConfigPayload(payload) {
    if (!payload || !payload.config) return;
    currentDoneHoldSecs = payload.config.done_hold_secs ?? 5;
    if (window.GlowySound) {
      window.GlowySound.configure(payload.config);
    }
  }

  async function init() {
    await listen("mascot-state", (event) => {
      if (event.payload && event.payload.state) {
        mascot.setState(event.payload.state);
        updateTooltip(event.payload);
      }
    });
    await listen("config-updated", (event) => {
      applyConfigPayload(event.payload);
    });
    await listen("sound-cue", (event) => {
      if (window.GlowySound && typeof event.payload === "string") {
        const isPreview = event.payload.startsWith("preview:");
        const cue = isPreview ? event.payload.slice("preview:".length) : event.payload;
        window.GlowySound.play(cue, { force: isPreview });
      }
    });

    const [initial, cfgPayload] = await Promise.all([
      invoke("get_mascot_state"),
      invoke("get_user_config"),
    ]);
    applyConfigPayload(cfgPayload);
    if (initial && initial.state) {
      mascot.setState(initial.state);
      updateTooltip(initial);
    }
  }

  init().catch((err) => console.error("Mascot init failed:", err));
})();
