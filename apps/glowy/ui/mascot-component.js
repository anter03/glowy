/**
 * Isolated Glowy mascot component.
 *
 * Contract: receives ONLY the state name (`idle`, `thinking`, `working`,
 * `request`, `done`). In Milestone 5 this file will be replaced with animated
 * WebM/WebP clips without touching any other frontend or backend logic.
 */
window.GlowyMascotComponent = (() => {
  const VALID_STATES = new Set(["idle", "thinking", "working", "request", "done"]);

  function mount(container) {
    const orb = document.createElement("div");
    orb.className = "mascot-orb";
    orb.dataset.state = "idle";
    container.replaceChildren(orb);

    return {
      setState(stateName) {
        const normalized = VALID_STATES.has(stateName) ? stateName : "idle";
        orb.dataset.state = normalized;
      },
    };
  }

  return { mount };
})();
