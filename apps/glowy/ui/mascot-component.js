/**
 * Isolated Glowy mascot component (Milestone 5 — animated WebP clips).
 *
 * Contract: receives ONLY the state name (`idle`, `thinking`, `working`,
 * `request`, `done`). Preloads all 5 transparent WebP animations for instant
 * zero-flicker transitions and falls back to the colored orb if an asset fails
 * to load.
 */
window.GlowyMascotComponent = (() => {
  const STATES = ["idle", "thinking", "working", "request", "done"];
  const VALID_STATES = new Set(STATES);

  function mount(container) {
    const wrapper = document.createElement("div");
    wrapper.className = "mascot-stage";

    const fallbackOrb = document.createElement("div");
    fallbackOrb.className = "mascot-orb hidden";
    fallbackOrb.dataset.state = "idle";
    wrapper.appendChild(fallbackOrb);

    const sprites = new Map();
    const failed = new Set();

    for (const state of STATES) {
      const img = document.createElement("img");
      img.className = "mascot-sprite";
      img.src = `assets/${state}.webp`;
      img.alt = `Glowy (${state})`;
      img.draggable = false;
      img.dataset.state = state;
      if (state === "idle") {
        img.classList.add("active");
      }
      img.addEventListener("error", () => {
        failed.add(state);
        if (currentState === state) {
          showState(state);
        }
      });
      sprites.set(state, img);
      wrapper.appendChild(img);
    }

    container.replaceChildren(wrapper);

    let currentState = "idle";

    function showState(stateName) {
      const normalized = VALID_STATES.has(stateName) ? stateName : "idle";
      currentState = normalized;
      fallbackOrb.dataset.state = normalized;

      const useFallback = failed.has(normalized);
      fallbackOrb.classList.toggle("hidden", !useFallback);

      for (const [state, img] of sprites.entries()) {
        img.classList.toggle("active", !useFallback && state === normalized);
      }
    }

    return {
      setState: showState,
    };
  }

  return { mount };
})();
