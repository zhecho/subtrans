// Pure subtitle-track selection over a Netflix player manifest. Loaded in the page (MAIN world)
// before page-hook.js; exposes globalThis.subtransTracks. No side effects.
(function () {
  "use strict";

  // Text formats the app can parse, best first.
  const FORMATS = ["webvtt-lssdh-ios8", "dfxp-ls-sdh", "simplesdh", "imsc1.1"];

  const base = (lang) => String(lang || "").toLowerCase().split("-")[0];

  function downloadUrl(dl) {
    if (!dl) return null;
    if (dl.downloadUrls && typeof dl.downloadUrls === "object") {
      const first = Object.values(dl.downloadUrls).find((u) => typeof u === "string");
      if (first) return first;
    }
    if (Array.isArray(dl.urls)) {
      const first = dl.urls.find((u) => u && typeof u.url === "string");
      if (first) return first.url;
    }
    return null;
  }

  // The best supported downloadable of a track, or null.
  function usable(track) {
    if (!track || track.isNoneTrack || track.isForcedNarrative || !track.ttDownloadables) return null;
    for (const formatKey of FORMATS) {
      const url = downloadUrl(track.ttDownloadables[formatKey]);
      if (url) return { lang: track.language, formatKey, url, cc: track.rawTrackType === "closedcaptions" };
    }
    return null;
  }

  // Exact language first, then same base language; plain subtitles before closed captions.
  function bestFor(cands, lang) {
    const want = String(lang || "").toLowerCase();
    const rank = (c) => (c.lang.toLowerCase() === want ? 0 : 2) + (c.cc ? 1 : 0);
    const matching = cands.filter((c) => base(c.lang) === base(want));
    matching.sort((a, b) => rank(a) - rank(b));
    return matching[0] || null;
  }

  function pickTrack(manifest, targetLang) {
    const tracks = (manifest && manifest.timedtexttracks) || [];
    const cands = tracks.map(usable).filter(Boolean);
    if (cands.length === 0) return null;
    const audio = ((manifest && manifest.audio_tracks) || []).find((a) => a && a.isNative);
    const order = [
      [targetLang, true],
      ["en", false],
      [audio && audio.language, false],
    ];
    for (const [lang, native] of order) {
      if (!lang) continue;
      const c = bestFor(cands, lang);
      if (c) return { lang: c.lang, formatKey: c.formatKey, url: c.url, native: native && base(c.lang) === base(targetLang) };
    }
    const c = cands.find((x) => !x.cc) || cands[0];
    return { lang: c.lang, formatKey: c.formatKey, url: c.url, native: false };
  }

  // The object carrying `timedtexttracks` (the manifest itself, its `result`, or a nested value).
  function findManifest(value, depth = 0) {
    if (!value || typeof value !== "object" || depth > 3) return null;
    if (Array.isArray(value.timedtexttracks)) return value;
    if (Array.isArray(value)) return null;
    for (const key of Object.keys(value)) {
      const v = value[key];
      if (v && typeof v === "object") {
        const found = findManifest(v, depth + 1);
        if (found) return found;
      }
    }
    return null;
  }

  globalThis.subtransTracks = Object.freeze({ pickTrack, findManifest });
})();
