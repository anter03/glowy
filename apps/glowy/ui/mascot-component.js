/**
 * Isolated Glowy mascot component.
 *
 * Contract: receives ONLY the state name (`idle`, `thinking`, `working`,
 * `request`, `done`). Combines the original painted flame-ghost concept sprites
 * (lossless transparent 256x256 WebP, preloaded for zero-flicker cross-fades)
 * with 60 fps organic CSS motion and subtle layered SVG micro-effects.
 */
window.GlowyMascotComponent = (() => {
  const STATES = ["idle", "thinking", "working", "request", "done"];
  const VALID_STATES = new Set(STATES);
  const SVG_NS = "http://www.w3.org/2000/svg";

  function svgEl(tag, attrs = {}, children = []) {
    const node = document.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) {
      node.setAttribute(k, String(v));
    }
    for (const child of children) {
      node.appendChild(child);
    }
    return node;
  }

  function buildVfxOverlay() {
    // Idle: soft rising light motes
    const vfxIdle = svgEl("g", { class: "vfx vfx-idle" }, [
      svgEl("circle", { class: "mote m1", cx: "88", cy: "44", r: "2.4", fill: "#BFF3FF" }),
      svgEl("circle", { class: "mote m2", cx: "32", cy: "54", r: "1.8", fill: "#BFF3FF" }),
    ]);

    // Thinking: soft thought bubble with 3 sequential pulsing dots
    const vfxThinking = svgEl("g", { class: "vfx vfx-thinking" }, [
      svgEl("circle", { cx: "29", cy: "36", r: "2.1", fill: "#FFF5CC", opacity: "0.85" }),
      svgEl("circle", { cx: "24", cy: "30", r: "2.9", fill: "#FFF5CC", opacity: "0.9" }),
      svgEl("rect", {
        x: "6",
        y: "11",
        width: "26",
        height: "15",
        rx: "7.5",
        fill: "#FFF8DC",
        "fill-opacity": "0.94",
        stroke: "#FFD166",
        "stroke-width": "1.1",
      }),
      svgEl("circle", { class: "tdot td1", cx: "13", cy: "18.5", r: "1.6", fill: "#B45309" }),
      svgEl("circle", { class: "tdot td2", cx: "19", cy: "18.5", r: "1.6", fill: "#B45309" }),
      svgEl("circle", { class: "tdot td3", cx: "25", cy: "18.5", r: "1.6", fill: "#B45309" }),
    ]);

    // Working: energetic swirling amber orbit beneath tail
    const vfxWorking = svgEl("g", { class: "vfx vfx-working" }, [
      svgEl("ellipse", {
        class: "work-orbit",
        cx: "60",
        cy: "98",
        rx: "25",
        ry: "5.5",
        fill: "none",
        stroke: "#FDE68A",
        "stroke-width": "2.2",
        "stroke-linecap": "round",
        "stroke-dasharray": "22 14 10 16",
      }),
    ]);

    // Request: curved glowing exclamation mark (!) above the flame tip
    const vfxRequest = svgEl("g", { class: "vfx vfx-request" }, [
      svgEl("g", { class: "req-bang" }, [
        svgEl("path", {
          d: "M88 8 C91 8 92.5 10 91.5 13 L88.5 22 C88 23.6 86.2 23.6 85.8 22 L84.5 13 C84 10 85.5 8 88 8 Z",
          fill: "#FFF1EB",
          stroke: "#FF6B4A",
          "stroke-width": "1.2",
        }),
        svgEl("circle", {
          cx: "86.8",
          cy: "27.5",
          r: "2.6",
          fill: "#FFF1EB",
          stroke: "#FF6B4A",
          "stroke-width": "1.2",
        }),
      ]),
    ]);

    // Done: twinkling emerald/gold stars
    const vfxDone = svgEl("g", { class: "vfx vfx-done" }, [
      svgEl("path", {
        class: "dstar ds1",
        d: "M22 24 L23.8 28.2 L28 30 L23.8 31.8 L22 36 L20.2 31.8 L16 30 L20.2 28.2 Z",
        fill: "#A7F3D0",
      }),
      svgEl("path", {
        class: "dstar ds2",
        d: "M96 22 L97.8 26.2 L102 28 L97.8 29.8 L96 34 L94.2 29.8 L90 28 L94.2 26.2 Z",
        fill: "#FDE68A",
      }),
    ]);

    // Easter Egg (Poke KO): Pokemon-style X-eyes + orbiting dizzy stars (hidden unless .poke-ko is active)
    const vfxKo = svgEl("g", { class: "vfx-ko" }, [
      svgEl("ellipse", {
        cx: "60",
        cy: "20",
        rx: "20",
        ry: "5.5",
        fill: "none",
        stroke: "#FDE68A",
        "stroke-width": "1.6",
        "stroke-dasharray": "6 6",
        opacity: "0.9",
      }),
      svgEl("path", {
        class: "ko-star ks1",
        d: "M42 15 L43.4 18.6 L47 20 L43.4 21.4 L42 25 L40.6 21.4 L37 20 L40.6 18.6 Z",
        fill: "#FDE68A",
      }),
      svgEl("path", {
        class: "ko-star ks2",
        d: "M78 15 L79.4 18.6 L83 20 L79.4 21.4 L78 25 L76.6 21.4 L73 20 L76.6 18.6 Z",
        fill: "#BFF3FF",
      }),
      // Soft eye-mask circles + crisp X-eyes positioned cleanly over the flame-ghost's eyes
      svgEl("circle", { cx: "48.5", cy: "63.5", r: "6.4", fill: "#182230", opacity: "0.88" }),
      svgEl("circle", { cx: "71.5", cy: "63.5", r: "6.4", fill: "#182230", opacity: "0.88" }),
      svgEl("path", {
        d: "M45.2 60.2 L51.8 66.8 M51.8 60.2 L45.2 66.8",
        stroke: "#F8FAFC",
        "stroke-width": "2.2",
        "stroke-linecap": "round",
      }),
      svgEl("path", {
        d: "M68.2 60.2 L74.8 66.8 M74.8 60.2 L68.2 66.8",
        stroke: "#F8FAFC",
        "stroke-width": "2.2",
        "stroke-linecap": "round",
      }),
    ]);

    return svgEl(
      "svg",
      {
        class: "mascot-vfx",
        viewBox: "0 0 120 120",
        "aria-hidden": "true",
      },
      [vfxIdle, vfxThinking, vfxWorking, vfxRequest, vfxDone, vfxKo]
    );
  }

  function mount(container) {
    const stage = document.createElement("div");
    stage.className = "mascot-stage";
    stage.dataset.state = "idle";

    const rig = document.createElement("div");
    rig.className = "mascot-rig";

    const fallbackOrb = document.createElement("div");
    fallbackOrb.className = "mascot-orb hidden";
    fallbackOrb.dataset.state = "idle";
    rig.appendChild(fallbackOrb);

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
          applyState(state);
        }
      });
      sprites.set(state, img);
      rig.appendChild(img);
    }

    rig.appendChild(buildVfxOverlay());
    stage.appendChild(rig);
    container.replaceChildren(stage);

    let currentState = "idle";
    let koTimer = null;

    function clearKo() {
      if (koTimer) {
        clearTimeout(koTimer);
        koTimer = null;
      }
      stage.classList.remove("poke-ko");
    }

    function applyState(stateName) {
      const normalized = VALID_STATES.has(stateName) ? stateName : "idle";
      const changed = currentState !== normalized;
      currentState = normalized;
      stage.dataset.state = normalized;
      fallbackOrb.dataset.state = normalized;

      // Interrupt Easter Egg immediately if real agent activity starts.
      if (normalized === "request" || normalized === "working" || normalized === "thinking") {
        clearKo();
      }

      const useFallback = failed.has(normalized);
      fallbackOrb.classList.toggle("hidden", !useFallback);

      for (const [state, img] of sprites.entries()) {
        img.classList.toggle("active", !useFallback && state === normalized);
      }

      if (changed && (normalized === "request" || normalized === "done")) {
        stage.classList.remove("pop-enter");
        void stage.offsetWidth;
        stage.classList.add("pop-enter");
      }
    }

    function triggerSquish() {
      stage.classList.remove("click-squish");
      void stage.offsetWidth;
      stage.classList.add("click-squish");
    }

    function triggerPokeKo() {
      if (currentState !== "idle" && currentState !== "done") return false;
      clearKo();
      void stage.offsetWidth;
      stage.classList.add("poke-ko");
      koTimer = setTimeout(() => {
        stage.classList.remove("poke-ko");
        koTimer = null;
      }, 1650);
      return true;
    }

    return {
      setState: applyState,
      getState: () => currentState,
      triggerSquish,
      triggerPokeKo,
    };
  }

  return { mount };
})();
