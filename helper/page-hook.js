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
    manifests: new Map(), // movieId -> normalized manifest, merged across hydration updates
    sentKey: null, // "movieId|target|lang|format" fetched (or being fetched)
    lastSubs: null,
    lastSubsKey: null,
    lastMovie: null,
    lastClock: 0,
    session: null, // the service worker's connection id: a new one means the app needs everything again
    styleEl: null,
  };

  const movieIdFromPath = () => {
    const m = location.pathname.match(/\/watch\/(\d+)/);
    return m ? m[1] : null;
  };
  const send = (msg) => window.postMessage({ [MARK]: "page", msg }, location.origin);

  function onParsed(value) {
    const raw = T.findManifest(value);
    if (!raw) return;
    const m = T.normalize(raw);
    const id = m.movieId || movieIdFromPath();
    if (!id) return;
    const merged = state.manifests.has(id) ? T.merge(state.manifests.get(id), m) : m;
    state.manifests.set(id, merged);
    window.__subtransLastTracks = merged.tracks; // for debugging in the console
    maybeSend();
  }

  JSON.parse = function (text) {
    const value = origParse.apply(this, arguments);
    try {
      if (typeof text === "string" && (text.includes("textTracks") || text.includes("timedtexttracks"))) onParsed(value);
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
    // Re-picked on every manifest update: a later hydration may offer the target language.
    const track = T.pickTrack(state.manifests.get(id), state.target);
    const key = [id, state.target, track ? track.lang : "-", track ? track.formatKey : "-"].join("|");
    if (state.sentKey === key) return;
    state.sentKey = key;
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
    state.connected = !!ev.data.connected;
    const newSession = state.connected && !!ev.data.session && ev.data.session !== state.session;
    if (newSession) state.session = ev.data.session;
    setNetflixSubsHidden(state.connected);
    if (ev.data.target && ev.data.target !== state.target) {
      state.target = ev.data.target;
      state.sentKey = null;
    }
    if (newSession && state.lastSubs && state.lastSubsKey === state.sentKey && state.lastSubs.movie_id === movieIdFromPath()) {
      send(state.lastSubs); // the app (re)started: it needs the track again
    }
    maybeSend();
    // A paused video fires no media events, and ticks sent before the connection were dropped:
    // tell the app where the video is and whether it plays.
    if (newSession) {
      const v = document.querySelector("video");
      const id = movieIdFromPath();
      if (v && id) sendClock(v, id);
    }
  });

  const sendClock = (v, id) =>
    send({ type: "clock", movie_id: id, current_time_s: v.currentTime, playing: !v.paused && !v.ended, rate: v.playbackRate });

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
    sendClock(v, id);
  }
  for (const t of ["timeupdate", "play", "playing", "pause", "seeked", "ratechange"]) {
    document.addEventListener(t, onMedia, true);
  }
})();
