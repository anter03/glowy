(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const root = document.getElementById("mascot-root");
  const mascot = window.GlowyMascotComponent.mount(root);

  const DRAG_THRESHOLD_PX = 4;
  let pointerDown = false;
  let startedDrag = false;
  let downX = 0;
  let downY = 0;

  root.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    pointerDown = true;
    startedDrag = false;
    downX = e.screenX;
    downY = e.screenY;
  });

  window.addEventListener("mousemove", (e) => {
    if (!pointerDown || startedDrag) return;
    const dx = e.screenX - downX;
    const dy = e.screenY - downY;
    if (Math.hypot(dx, dy) >= DRAG_THRESHOLD_PX) {
      startedDrag = true;
      pointerDown = false;
      invoke("start_mascot_drag").catch((err) =>
        console.error("Failed to start drag:", err)
      );
    }
  });

  window.addEventListener("mouseup", (e) => {
    if (e.button !== 0) return;
    if (pointerDown && !startedDrag) {
      invoke("toggle_card").catch((err) =>
        console.error("Failed to toggle card:", err)
      );
    }
    pointerDown = false;
    startedDrag = false;
  });

  root.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    invoke("show_mascot_menu").catch((err) =>
      console.error("Failed to open context menu:", err)
    );
  });

  async function init() {
    await listen("mascot-state", (event) => {
      if (event.payload && event.payload.state) {
        mascot.setState(event.payload.state);
      }
    });
    const initial = await invoke("get_mascot_state");
    if (initial && initial.state) {
      mascot.setState(initial.state);
    }
  }

  init().catch((err) => console.error("Mascot init failed:", err));
})();
