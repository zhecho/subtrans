// Runs in the Netflix page (MAIN world) before the player. Reads, never modifies: it watches the
// player's manifest as the page parses it, downloads the chosen subtitle track (the same file the
// player itself would fetch), and reports the <video> clock. Talks to relay.js via postMessage.
(function () {
  "use strict";
  const MARK = "__subtrans__";
  const T = globalThis.subtransTracks;
  if (!T || globalThis.__subtransHooked) return;
  globalThis.__subtransHooked = true;

  const origParse = JSON.parse;
  const origJson = Response.prototype.json;
  const origFetch = window.fetch.bind(window);
  const CLOCK_MIN_MS = 250;

  const state = {
    connected: false,
    target: null,
    manifests: new Map(), // movieId -> manifest
    sentKey: null, // "movieId|target" whose subtitles were fetched (or are being fetched)
    lastSubs: null,
    lastSubsKey: null,
    lastMovie: null,
    lastClock: 0,
    styleEl: null,
  };

  const movieIdFromPath = () => {
    const m = location.pathname.match(/\/watch\/(\d+)/);
    return m ? m[1] : null;
  };
  const send = (msg) => window.postMessage({ [MARK]: "page", msg }, location.origin);

  function onParsed(value) {
    const m = T.findManifest(value);
    if (!m) return;
    const id = m.movieId != null ? String(m.movieId) : movieIdFromPath();
    if (!id) return;
    state.manifests.set(id, m);
    window.__subtransLastTracks = m.timedtexttracks; // for debugging in the console
    maybeSend();
  }

  JSON.parse = function (text) {
    const value = origParse.apply(this, arguments);
    try {
      if (typeof text === "string" && text.includes("timedtexttracks")) onParsed(value);
    } catch (_) {}
    return value;
  };
  Response.prototype.json = function () {
    return origJson.apply(this, arguments).then((value) => {
      try {
        onParsed(value);
      } catch (_) {}
      return value;
    });
  };

  async function maybeSend() {
    const id = movieIdFromPath();
    if (!id || !state.target || !state.manifests.has(id)) return;
    const key = id + "|" + state.target;
    if (state.sentKey === key) return;
    state.sentKey = key;
    const track = T.pickTrack(state.manifests.get(id), state.target);
    if (!track) {
      send({ type: "no_subtitles", movie_id: id, reason: "no text subtitle track" });
      return;
    }
    try {
      const resp = await origFetch(track.url);
      if (!resp.ok) throw new Error("HTTP " + resp.status);
      const body = await resp.text();
      if (state.sentKey !== key) return; // superseded by another title or language
      state.lastSubs = { type: "subtitles", movie_id: id, lang: track.lang, format: track.formatKey, body };
      state.lastSubsKey = key;
      send(state.lastSubs);
    } catch (e) {
      if (state.sentKey === key) state.sentKey = null; // retry on the next config/connect
      send({ type: "no_subtitles", movie_id: id, reason: "download failed: " + (e && e.message) });
    }
  }

  function setNetflixSubsHidden(hidden) {
    if (hidden && !state.styleEl) {
      const s = document.createElement("style");
      s.textContent = ".player-timedtext { display: none !important; }";
      (document.head || document.documentElement).appendChild(s);
      state.styleEl = s;
    } else if (!hidden && state.styleEl) {
      state.styleEl.remove();
      state.styleEl = null;
    }
  }

  // Connection state and target language from the extension.
  window.addEventListener("message", (ev) => {
    if (ev.source !== window || !ev.data || ev.data[MARK] !== "ext") return;
    const wasConnected = state.connected;
    state.connected = !!ev.data.connected;
    setNetflixSubsHidden(state.connected);
    if (ev.data.target && ev.data.target !== state.target) {
      state.target = ev.data.target;
      state.sentKey = null;
    }
    const current = movieIdFromPath() + "|" + state.target;
    if (state.connected && !wasConnected && state.lastSubs && state.lastSubsKey === current && state.sentKey === current) {
      send(state.lastSubs); // the app (re)started: it needs the track again
    }
    maybeSend();
  });

  // The playback clock. Media events do not bubble, so listen in the capture phase.
  function onMedia(ev) {
    const v = ev.target;
    if (!(v instanceof HTMLVideoElement)) return;
    const id = movieIdFromPath();
    if (!id) return;
    if (id !== state.lastMovie) {
      state.lastMovie = id; // next episode: same page, new title
      maybeSend();
    }
    const now = performance.now();
    if (ev.type === "timeupdate" && now - state.lastClock < CLOCK_MIN_MS) return;
    state.lastClock = now;
    send({ type: "clock", movie_id: id, current_time_s: v.currentTime, playing: !v.paused && !v.ended, rate: v.playbackRate });
  }
  for (const t of ["timeupdate", "play", "playing", "pause", "seeked", "ratechange"]) {
    document.addEventListener(t, onMedia, true);
  }
})();
