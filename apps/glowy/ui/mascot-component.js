/**
 * Isolated Glowy mascot component (2.5D glossy layered SVG, 60 fps CSS animations).
 *
 * Contract: receives ONLY the state name (`idle`, `thinking`, `working`,
 * `request`, `done`). Based directly on the translucent flame-ghost concept:
 * single consistent character across all 5 states, zero chroma-key halos,
 * zero loop cuts, smooth 350ms color/glow transitions.
 */
window.GlowyMascotComponent = (() => {
  const VALID_STATES = new Set(["idle", "thinking", "working", "request", "done"]);
  const SVG_NS = "http://www.w3.org/2000/svg";
  let instanceCounter = 0;

  function el(tag, attrs = {}, children = []) {
    const node = document.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) {
      node.setAttribute(k, String(v));
    }
    for (const child of children) {
      node.appendChild(child);
    }
    return node;
  }

  function buildMascotSvg() {
    instanceCounter += 1;
    const p = `g${instanceCounter}`;
    const bodyGrad = `url(#${p}-body)`;
    const coreGrad = `url(#${p}-core)`;
    const glossGrad = `url(#${p}-gloss)`;
    const shadowGrad = `url(#${p}-shadow)`;

    const defs = el("defs", {}, [
      // Translucent 3D-like body radial gradient driven by CSS custom properties
      el("radialGradient", { id: `${p}-body`, cx: "38%", cy: "32%", r: "68%" }, [
        el("stop", { offset: "0%", "stop-color": "var(--body-highlight)" }),
        el("stop", { offset: "48%", "stop-color": "var(--body-mid)" }),
        el("stop", { offset: "100%", "stop-color": "var(--body-deep)" }),
      ]),
      // Inner luminous core
      el("radialGradient", { id: `${p}-core`, cx: "50%", cy: "48%", r: "50%" }, [
        el("stop", { offset: "0%", "stop-color": "#FFFFFF", "stop-opacity": "0.55" }),
        el("stop", { offset: "65%", "stop-color": "var(--body-highlight)", "stop-opacity": "0.18" }),
        el("stop", { offset: "100%", "stop-color": "var(--body-mid)", "stop-opacity": "0" }),
      ]),
      // Glossy top-left specular shine
      el("linearGradient", { id: `${p}-gloss`, x1: "0%", y1: "0%", x2: "0%", y2: "100%" }, [
        el("stop", { offset: "0%", "stop-color": "#FFFFFF", "stop-opacity": "0.78" }),
        el("stop", { offset: "100%", "stop-color": "#FFFFFF", "stop-opacity": "0" }),
      ]),
      // Soft floor ambient glow
      el("radialGradient", { id: `${p}-shadow`, cx: "50%", cy: "50%", r: "50%" }, [
        el("stop", { offset: "0%", "stop-color": "var(--state-accent)", "stop-opacity": "0.42" }),
        el("stop", { offset: "100%", "stop-color": "var(--state-accent)", "stop-opacity": "0" }),
      ]),
    ]);

    // Ground soft ambient glow ellipse
    const groundGlow = el("ellipse", {
      class: "glowy-ground",
      cx: "60",
      cy: "107",
      rx: "20",
      ry: "4.5",
      fill: shadowGrad,
    });

    // --- State-specific background/top accessories ---

    // Idle: soft floating bubble
    const accIdle = el("g", { class: "acc acc-idle" }, [
      el("circle", { cx: "83", cy: "33", r: "4", fill: "#C9F3FF", opacity: "0.75" }),
      el("circle", { cx: "81.8", cy: "31.8", r: "1.2", fill: "#FFFFFF", opacity: "0.95" }),
      el("circle", { cx: "36", cy: "45", r: "2.2", fill: "#C9F3FF", opacity: "0.55" }),
    ]);

    // Thinking: compact translucent thought bubble + 3 pulsing dots + 2 sparkles
    const accThinking = el("g", { class: "acc acc-thinking" }, [
      el("circle", { cx: "32", cy: "43", r: "2.3", fill: "#FFF7DB", opacity: "0.85" }),
      el("circle", { cx: "27", cy: "36", r: "3.2", fill: "#FFF7DB", opacity: "0.9" }),
      el("path", {
        d: "M17 27 C12 27 10 23 12.5 19.5 C12 15.5 16.5 13 20.5 15 C23 12 29 12.5 30.5 16 C34.5 16.5 36 21 33 24.5 C33.5 27 30.5 28.5 28 27.5 C25.5 29 20.5 29 17 27 Z",
        fill: "#FFF8E1",
        "fill-opacity": "0.92",
        stroke: "#FFE082",
        "stroke-width": "1",
      }),
      el("circle", { class: "think-dot d1", cx: "18", cy: "21.5", r: "1.6", fill: "#B45309" }),
      el("circle", { class: "think-dot d2", cx: "23", cy: "21.5", r: "1.6", fill: "#B45309" }),
      el("circle", { class: "think-dot d3", cx: "28", cy: "21.5", r: "1.6", fill: "#B45309" }),
      el("path", {
        class: "sparkle s1",
        d: "M90 34 L91.5 38 L95.5 39.5 L91.5 41 L90 45 L88.5 41 L84.5 39.5 L88.5 38 Z",
        fill: "#FFE599",
      }),
    ]);

    // Working: energetic swirling amber orbit around tail
    const accWorking = el("g", { class: "acc acc-working" }, [
      el("ellipse", {
        class: "work-ring r1",
        cx: "60",
        cy: "91",
        rx: "26",
        ry: "6.5",
        fill: "none",
        stroke: "#FDE68A",
        "stroke-width": "2.2",
        "stroke-linecap": "round",
        "stroke-dasharray": "24 14 10 18",
      }),
      el("path", {
        class: "sparkle s2",
        d: "M24 44 L25.4 47.6 L29 49 L25.4 50.4 L24 54 L22.6 50.4 L19 49 L22.6 47.6 Z",
        fill: "#FDE68A",
      }),
      el("path", {
        class: "sparkle s3",
        d: "M95 50 L96.2 53 L99.2 54.2 L96.2 55.4 L95 58.4 L93.8 55.4 L90.8 54.2 L93.8 53 Z",
        fill: "#FBBF24",
      }),
    ]);

    // Request: clean glowing exclamation mark (!) + soft pulse arcs
    const accRequest = el("g", { class: "acc acc-request" }, [
      el("g", { class: "alert-badge" }, [
        el("rect", {
          x: "57",
          y: "4",
          width: "6",
          height: "13",
          rx: "3",
          fill: "#FFF3EE",
          stroke: "#FF6B4A",
          "stroke-width": "1.2",
        }),
        el("circle", {
          cx: "60",
          cy: "21.5",
          r: "3",
          fill: "#FFF3EE",
          stroke: "#FF6B4A",
          "stroke-width": "1.2",
        }),
        el("path", {
          class: "alert-wave",
          d: "M49 8 C46 11.5 46 16.5 49 20",
          fill: "none",
          stroke: "#FF9F87",
          "stroke-width": "2",
          "stroke-linecap": "round",
        }),
        el("path", {
          class: "alert-wave",
          d: "M71 8 C74 11.5 74 16.5 71 20",
          fill: "none",
          stroke: "#FF9F87",
          "stroke-width": "2",
          "stroke-linecap": "round",
        }),
      ]),
      // Emphasis dashes on sides
      el("line", {
        x1: "23",
        y1: "46",
        x2: "17",
        y2: "42",
        stroke: "#FFB09C",
        "stroke-width": "2.2",
        "stroke-linecap": "round",
      }),
      el("line", {
        x1: "97",
        y1: "46",
        x2: "103",
        y2: "42",
        stroke: "#FFB09C",
        "stroke-width": "2.2",
        "stroke-linecap": "round",
      }),
    ]);

    // Done: crisp twinkling emerald/gold 4-point stars
    const accDone = el("g", { class: "acc acc-done" }, [
      el("path", {
        class: "done-star ds1",
        d: "M24 30 L26 35 L31 37 L26 39 L24 44 L22 39 L17 37 L22 35 Z",
        fill: "#A7F3D0",
      }),
      el("path", {
        class: "done-star ds2",
        d: "M94 28 L96 33 L101 35 L96 37 L94 42 L92 37 L87 35 L92 33 Z",
        fill: "#FDE68A",
      }),
      el("path", {
        class: "done-star ds3",
        d: "M84 15 L85.4 18.6 L89 20 L85.4 21.4 L84 25 L82.6 21.4 L79 20 L82.6 18.6 Z",
        fill: "#6EE7B7",
      }),
      el("circle", { cx: "35", cy: "20", r: "2.3", fill: "#FDE68A" }),
      el("circle", { cx: "99", cy: "54", r: "2", fill: "#A7F3D0" }),
    ]);

    // --- Character layered body ---

    // Curled ghostly tail
    const tail = el("path", {
      class: "glowy-tail",
      d: "M47 84 C47 93 52 100 62 100 C70 100 76 96 77 91 C74 93.5 69 94 66 91.5 C64 89.5 65 86 68 84 Z",
      fill: bodyGrad,
      stroke: "var(--body-rim)",
      "stroke-width": "1.2",
    });

    // Flame tip (sways gently)
    const flameTip = el("path", {
      class: "glowy-flame-tip",
      d: "M47 42 C48 31 56 26 60 19 C61 25 65 28 69 33 C72 37 73 40 73 43 Z",
      fill: bodyGrad,
    });

    // Main translucent round teardrop body
    const torso = el("path", {
      class: "glowy-torso",
      d: "M60 28 C76 28 85 41 85 57 C85 73 75 87 60 88 C45 87 35 73 35 57 C35 41 44 28 60 28 Z",
      fill: bodyGrad,
      stroke: "var(--body-rim)",
      "stroke-width": "1.4",
    });

    // Inner core glow & glossy specular highlights
    const innerCore = el("ellipse", {
      cx: "59",
      cy: "60",
      rx: "18",
      ry: "19",
      fill: coreGrad,
    });
    const topGloss = el("ellipse", {
      cx: "49",
      cy: "42",
      rx: "9",
      ry: "5.5",
      transform: "rotate(-24 49 42)",
      fill: glossGrad,
    });
    const smallGloss = el("circle", {
      cx: "44",
      cy: "50",
      r: "2.3",
      fill: "#FFFFFF",
      opacity: "0.65",
    });

    // Rosy cheeks
    const cheeks = el("g", { class: "glowy-cheeks" }, [
      el("ellipse", { cx: "45", cy: "63", rx: "4.6", ry: "2.8", fill: "var(--cheek-color)", opacity: "0.55" }),
      el("ellipse", { cx: "75", cy: "63", rx: "4.6", ry: "2.8", fill: "var(--cheek-color)", opacity: "0.55" }),
    ]);

    // --- Hands per state ---
    // Default / Idle folded hands
    const handsIdle = el("g", { class: "hands hands-idle" }, [
      el("ellipse", {
        cx: "51",
        cy: "76",
        rx: "6.5",
        ry: "4.5",
        transform: "rotate(18 51 76)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
      el("ellipse", {
        cx: "69",
        cy: "76",
        rx: "6.5",
        ry: "4.5",
        transform: "rotate(-18 69 76)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
    ]);

    // Thinking: right hand up to chin, left hand relaxed
    const handsThinking = el("g", { class: "hands hands-thinking" }, [
      el("ellipse", {
        cx: "53",
        cy: "71",
        rx: "5.5",
        ry: "4.3",
        transform: "rotate(-28 53 71)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
      el("ellipse", {
        cx: "79",
        cy: "73",
        rx: "6",
        ry: "4",
        transform: "rotate(22 79 73)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
    ]);

    // Working: energetic outstretched forward hands
    const handsWorking = el("g", { class: "hands hands-working" }, [
      el("ellipse", {
        cx: "37",
        cy: "71",
        rx: "6.8",
        ry: "4.3",
        transform: "rotate(-25 37 71)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
      el("ellipse", {
        cx: "83",
        cy: "71",
        rx: "6.8",
        ry: "4.3",
        transform: "rotate(25 83 71)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
    ]);

    // Request / Done: raised arms!
    const handsRaised = el("g", { class: "hands hands-raised" }, [
      el("ellipse", {
        cx: "34",
        cy: "64",
        rx: "7.5",
        ry: "4.5",
        transform: "rotate(34 34 64)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
      el("ellipse", {
        cx: "86",
        cy: "64",
        rx: "7.5",
        ry: "4.5",
        transform: "rotate(-34 86 64)",
        fill: bodyGrad,
        stroke: "var(--body-rim)",
        "stroke-width": "1.1",
      }),
    ]);

    // --- Facial expressions per state ---

    // Idle: peaceful closed smiling eyes + soft smile
    const faceIdle = el("g", { class: "face face-idle" }, [
      el("path", {
        d: "M46 56 C48 59.5 52 59.5 54 56",
        fill: "none",
        stroke: "#1B3B52",
        "stroke-width": "2.4",
        "stroke-linecap": "round",
      }),
      el("path", {
        d: "M66 56 C68 59.5 72 59.5 74 56",
        fill: "none",
        stroke: "#1B3B52",
        "stroke-width": "2.4",
        "stroke-linecap": "round",
      }),
      el("path", {
        d: "M56 64 C58.5 66.5 61.5 66.5 64 64",
        fill: "none",
        stroke: "#1B3B52",
        "stroke-width": "2.1",
        "stroke-linecap": "round",
      }),
    ]);

    // Thinking: curious big eyes looking up-left + small mouth
    const faceThinking = el("g", { class: "face face-thinking" }, [
      el("circle", { cx: "50", cy: "56", r: "4.4", fill: "#3B2308" }),
      el("circle", { cx: "48.6", cy: "54.2", r: "1.6", fill: "#FFFFFF" }),
      el("circle", { cx: "51.6", cy: "57.6", r: "0.8", fill: "#FFFFFF", opacity: "0.7" }),
      el("circle", { cx: "70", cy: "56", r: "4.4", fill: "#3B2308" }),
      el("circle", { cx: "68.6", cy: "54.2", r: "1.6", fill: "#FFFFFF" }),
      el("circle", { cx: "71.6", cy: "57.6", r: "0.8", fill: "#FFFFFF", opacity: "0.7" }),
      el("path", {
        d: "M46 49.5 Q50 47.5 54 49.5",
        fill: "none",
        stroke: "#7C4A0B",
        "stroke-width": "1.6",
        "stroke-linecap": "round",
      }),
      el("path", {
        d: "M66 49.5 Q70 48 74 50",
        fill: "none",
        stroke: "#7C4A0B",
        "stroke-width": "1.6",
        "stroke-linecap": "round",
      }),
      el("circle", { cx: "60", cy: "65", r: "2", fill: "#5C3409" }),
    ]);

    // Working: determined confident eyes + angled brows + confident smile
    const faceWorking = el("g", { class: "face face-working" }, [
      el("circle", { cx: "50", cy: "57", r: "4.2", fill: "#3B1F06" }),
      el("circle", { cx: "48.8", cy: "55.4", r: "1.5", fill: "#FFFFFF" }),
      el("circle", { cx: "70", cy: "57", r: "4.2", fill: "#3B1F06" }),
      el("circle", { cx: "68.8", cy: "55.4", r: "1.5", fill: "#FFFFFF" }),
      el("path", {
        d: "M45.5 50.5 L54.5 52.8",
        stroke: "#78350F",
        "stroke-width": "2.1",
        "stroke-linecap": "round",
      }),
      el("path", {
        d: "M74.5 50.5 L65.5 52.8",
        stroke: "#78350F",
        "stroke-width": "2.1",
        "stroke-linecap": "round",
      }),
      el("path", {
        d: "M55.5 64.5 Q60 68 64.5 64.5",
        fill: "none",
        stroke: "#451A03",
        "stroke-width": "2.2",
        "stroke-linecap": "round",
      }),
    ]);

    // Request: wide surprised eyes + open "O" mouth
    const faceRequest = el("g", { class: "face face-request" }, [
      el("ellipse", { cx: "49.5", cy: "55.5", rx: "4.8", ry: "5.2", fill: "#3F120A" }),
      el("circle", { cx: "48", cy: "53.5", r: "1.9", fill: "#FFFFFF" }),
      el("circle", { cx: "51.2", cy: "57.5", r: "0.9", fill: "#FFFFFF", opacity: "0.8" }),
      el("ellipse", { cx: "70.5", cy: "55.5", rx: "4.8", ry: "5.2", fill: "#3F120A" }),
      el("circle", { cx: "69", cy: "53.5", r: "1.9", fill: "#FFFFFF" }),
      el("circle", { cx: "72.2", cy: "57.5", r: "0.9", fill: "#FFFFFF", opacity: "0.8" }),
      el("ellipse", { cx: "60", cy: "65.5", rx: "3.3", ry: "4.1", fill: "#5C160C" }),
    ]);

    // Done: joyful laughing curved eyes + big happy open smile
    const faceDone = el("g", { class: "face face-done" }, [
      el("path", {
        d: "M45.5 57 C47.5 52.5 52.5 52.5 54.5 57",
        fill: "none",
        stroke: "#064E3B",
        "stroke-width": "2.6",
        "stroke-linecap": "round",
      }),
      el("path", {
        d: "M65.5 57 C67.5 52.5 72.5 52.5 74.5 57",
        fill: "none",
        stroke: "#064E3B",
        "stroke-width": "2.6",
        "stroke-linecap": "round",
      }),
      el("path", {
        d: "M53.5 62.5 Q60 72 66.5 62.5 Z",
        fill: "#065F46",
      }),
      el("path", {
        d: "M56.5 66.5 Q60 69.5 63.5 66.5",
        fill: "none",
        stroke: "#6EE7B7",
        "stroke-width": "1.4",
        "stroke-linecap": "round",
      }),
    ]);

    const character = el("g", { class: "glowy-character" }, [
      tail,
      flameTip,
      torso,
      innerCore,
      topGloss,
      smallGloss,
      cheeks,
      handsIdle,
      handsThinking,
      handsWorking,
      handsRaised,
      faceIdle,
      faceThinking,
      faceWorking,
      faceRequest,
      faceDone,
    ]);

    return el(
      "svg",
      {
        class: "glowy-svg",
        viewBox: "0 0 120 120",
        width: "108",
        height: "108",
        role: "img",
        "aria-label": "Glowy mascot",
      },
      [defs, groundGlow, accIdle, accThinking, accWorking, accRequest, accDone, character]
    );
  }

  function mount(container) {
    const stage = document.createElement("div");
    stage.className = "mascot-stage";
    stage.dataset.state = "idle";
    stage.appendChild(buildMascotSvg());
    container.replaceChildren(stage);

    return {
      setState(stateName) {
        const normalized = VALID_STATES.has(stateName) ? stateName : "idle";
        const prev = stage.dataset.state;
        stage.dataset.state = normalized;

        // Re-trigger entry recoil animation when entering request or done
        if (prev !== normalized && (normalized === "request" || normalized === "done")) {
          stage.classList.remove("pop-enter");
          void stage.offsetWidth;
          stage.classList.add("pop-enter");
        }
      },
    };
  }

  return { mount };
})();
