// Pure subtitle-track selection over a Netflix player manifest. Loaded in the page (MAIN world)
// before page-hook.js; exposes globalThis.subtransTracks. No side effects.
//
// Netflix has served two manifest shapes: `timedtexttracks` / `ttDownloadables` / `audio_tracks`
// (older) and `textTracks` / `downloadables` / `audioTracks` (2026). Both are read. Only some
// tracks carry download URLs ("hydrated"); later manifests for the same title hydrate more, so
// manifests are normalized and merged per title.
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

  const trackList = (m) => (m && (Array.isArray(m.textTracks) ? m.textTracks : m.timedtexttracks)) || null;

  // { movieId, tracks: [{key, language, cc, none, forced, downloads: {format: url}}], audio: [{language, isNative}] }
  function normalize(manifest) {
    if (manifest && manifest.__normalized) return manifest;
    const tracks = (trackList(manifest) || []).filter(Boolean).map((t) => {
      const dls = t.downloadables || t.ttDownloadables || {};
      const downloads = {};
      for (const f of FORMATS) {
        const url = downloadUrl(dls[f]);
        if (url) downloads[f] = url;
      }
      return {
        key: t.id || [t.language, t.rawTrackType, !!t.isForcedNarrative, !!t.isNoneTrack].join("|"),
        language: t.language,
        cc: t.rawTrackType === "closedcaptions",
        none: !!t.isNoneTrack,
        forced: !!t.isForcedNarrative,
        downloads,
      };
    });
    const audio = ((manifest && (manifest.audioTracks || manifest.audio_tracks)) || [])
      .filter(Boolean)
      .map((a) => ({ language: a.language, isNative: !!a.isNative }));
    const movieId = manifest && manifest.movieId != null ? String(manifest.movieId) : null;
    return { __normalized: true, movieId, tracks, audio };
  }

  // Tracks of both, by key; a copy with download URLs beats one without.
  function merge(prev, next) {
    const a = normalize(prev), b = normalize(next);
    const byKey = new Map(a.tracks.map((t) => [t.key, t]));
    for (const t of b.tracks) {
      const old = byKey.get(t.key);
      if (!old || Object.keys(t.downloads).length > 0 || Object.keys(old.downloads).length === 0) byKey.set(t.key, t);
    }
    return { __normalized: true, movieId: b.movieId || a.movieId, tracks: [...byKey.values()], audio: b.audio.length ? b.audio : a.audio };
  }

  // The best supported download of a track, or null.
  function usable(t) {
    if (t.none || t.forced || !t.language) return null;
    const formatKey = FORMATS.find((f) => t.downloads[f]);
    return formatKey ? { lang: t.language, formatKey, url: t.downloads[formatKey], cc: t.cc } : null;
  }

  // Exact language first, then same base language; plain subtitles before closed captions.
  function bestFor(cands, lang) {
    const want = String(lang || "").toLowerCase();
    const rank = (c) => (c.lang.toLowerCase() === want ? 0 : 2) + (c.cc ? 1 : 0);
    const matching = cands.filter((c) => base(c.lang) === base(want));
    matching.sort((a, b) => rank(a) - rank(b));
    return matching[0] || null;
  }

  // Target language (shown as-is), else English, else the original audio language, else any.
  function pickTrack(manifest, targetLang) {
    const m = normalize(manifest);
    const cands = m.tracks.map(usable).filter(Boolean);
    if (cands.length === 0) return null;
    const original = m.audio.find((a) => a.isNative);
    const order = [
      [targetLang, true],
      ["en", false],
      [original && original.language, false],
    ];
    for (const [lang, native] of order) {
      if (!lang) continue;
      const c = bestFor(cands, lang);
      if (c) return { lang: c.lang, formatKey: c.formatKey, url: c.url, native: native && base(c.lang) === base(targetLang) };
    }
    const c = cands.find((x) => !x.cc) || cands[0];
    return { lang: c.lang, formatKey: c.formatKey, url: c.url, native: false };
  }

  // The object carrying the text-track list (the manifest itself, its `result`, or a nested value).
  function findManifest(value, depth = 0) {
    if (!value || typeof value !== "object" || depth > 3) return null;
    if (trackList(value) && Array.isArray(trackList(value))) return value;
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

  globalThis.subtransTracks = Object.freeze({ pickTrack, findManifest, normalize, merge });
})();
