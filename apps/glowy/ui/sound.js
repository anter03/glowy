/**
 * Zero-dependency Web Audio API synthesizer for Glowy.
 *
 * Produces soft, warm acoustic cues (marimba/bell style) with zero external
 * audio assets and zero network calls. Respects user mute/volume/done settings
 * and handles Chromium/WebView2 suspended AudioContext resumption cleanly.
 */
window.GlowySound = (() => {
  let ctx = null;
  let config = {
    enabled: true,
    volume: 35,
    onDone: true,
  };

  function getContext() {
    const AudioCtx = window.AudioContext || window.webkitAudioContext;
    if (!AudioCtx) return null;
    if (!ctx) {
      ctx = new AudioCtx();
    }
    return ctx;
  }

  // Eagerly unlock on any user gesture in case the host WebView suspended audio.
  function unlock() {
    const audioCtx = getContext();
    if (audioCtx && audioCtx.state === "suspended") {
      audioCtx.resume().catch(() => {});
    }
  }
  window.addEventListener("mousedown", unlock, { passive: true });
  window.addEventListener("keydown", unlock, { passive: true });

  function configure(userCfg) {
    if (!userCfg) return;
    if (typeof userCfg.sound_enabled === "boolean") {
      config.enabled = userCfg.sound_enabled;
    }
    if (typeof userCfg.sound_volume === "number") {
      config.volume = Math.max(0, Math.min(100, userCfg.sound_volume));
    }
    if (typeof userCfg.sound_on_done === "boolean") {
      config.onDone = userCfg.sound_on_done;
    }
  }

  function playTone(audioCtx, { type = "sine", freq, endFreq, startOffset = 0, duration = 0.14, gain = 0.2 }) {
    const now = audioCtx.currentTime + startOffset;
    const osc = audioCtx.createOscillator();
    const amp = audioCtx.createGain();

    osc.type = type;
    osc.frequency.setValueAtTime(freq, now);
    if (endFreq && endFreq !== freq) {
      osc.frequency.exponentialRampToValueAtTime(endFreq, now + duration);
    }

    const volFactor = Math.max(0.05, config.volume / 100);
    const peak = Math.max(0.001, gain * volFactor);
    amp.gain.setValueAtTime(0.0001, now);
    amp.gain.linearRampToValueAtTime(peak, now + 0.012);
    amp.gain.exponentialRampToValueAtTime(0.0001, now + duration);

    osc.connect(amp);
    amp.connect(audioCtx.destination);

    osc.start(now);
    osc.stop(now + duration + 0.02);
  }

  function scheduleCue(audioCtx, cue) {
    switch (cue) {
      case "request":
        // Warm ascending two-note marimba chime (C5 -> G5)
        playTone(audioCtx, { type: "sine", freq: 523.25, duration: 0.16, gain: 0.36, startOffset: 0 });
        playTone(audioCtx, { type: "triangle", freq: 783.99, duration: 0.22, gain: 0.28, startOffset: 0.095 });
        break;
      case "approve":
        // Soft crisp pop
        playTone(audioCtx, { type: "sine", freq: 587.33, endFreq: 740, duration: 0.09, gain: 0.22 });
        break;
      case "deny":
        // Gentle low descending tone
        playTone(audioCtx, { type: "triangle", freq: 329.63, endFreq: 220.0, duration: 0.16, gain: 0.26 });
        break;
      case "done":
        // Light crystalline 3-note finish chord (E5 -> G#5 -> B5)
        playTone(audioCtx, { type: "sine", freq: 659.25, duration: 0.18, gain: 0.24, startOffset: 0 });
        playTone(audioCtx, { type: "sine", freq: 830.61, duration: 0.2, gain: 0.22, startOffset: 0.07 });
        playTone(audioCtx, { type: "sine", freq: 987.77, duration: 0.28, gain: 0.24, startOffset: 0.14 });
        break;
      case "poke":
        // Snappy playful spark-puff sound
        playTone(audioCtx, { type: "triangle", freq: 480, endFreq: 720, duration: 0.08, gain: 0.22, startOffset: 0 });
        playTone(audioCtx, { type: "sine", freq: 660, endFreq: 420, duration: 0.11, gain: 0.18, startOffset: 0.065 });
        break;
      default:
        break;
    }
  }

  function play(cue, { force = false } = {}) {
    if (!force && (!config.enabled || config.volume <= 0)) return;
    if (!force && cue === "done" && !config.onDone) return;

    const audioCtx = getContext();
    if (!audioCtx) return;

    if (audioCtx.state === "suspended") {
      audioCtx
        .resume()
        .then(() => scheduleCue(audioCtx, cue))
        .catch(() => {});
    } else {
      scheduleCue(audioCtx, cue);
    }
  }

  return { configure, play };
})();
