// Unit tests for tracks.js: `node --test helper/`
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const ctx = {};
vm.runInNewContext(readFileSync(new URL("./tracks.js", import.meta.url), "utf8"), ctx);
const { pickTrack, findManifest } = ctx.subtransTracks;

const track = (language, fmt, extra = {}) => ({
  language,
  isNoneTrack: false,
  isForcedNarrative: false,
  rawTrackType: "subtitles",
  ttDownloadables: { [fmt]: { downloadUrls: { cdn1: `https://cdn/${language}.${fmt}` } } },
  ...extra,
});
const manifest = (tracks, audio = [{ language: "en", isNative: true }]) => ({ timedtexttracks: tracks, audio_tracks: audio });

test("target language first, flagged native", () => {
  const m = manifest([track("en", "dfxp-ls-sdh"), track("bg", "webvtt-lssdh-ios8")]);
  assert.deepEqual({ ...pickTrack(m, "bg") }, { lang: "bg", formatKey: "webvtt-lssdh-ios8", url: "https://cdn/bg.webvtt-lssdh-ios8", native: true });
});

test("english when the target is missing", () => {
  const m = manifest([track("fr", "imsc1.1"), track("en", "dfxp-ls-sdh")], [{ language: "fr", isNative: true }]);
  const t = pickTrack(m, "bg");
  assert.equal(t.lang, "en");
  assert.equal(t.native, false);
});

test("original audio language when neither target nor english exist", () => {
  const m = manifest([track("de", "simplesdh"), track("ja", "imsc1.1")], [{ language: "ja", isNative: true }]);
  assert.equal(pickTrack(m, "bg").lang, "ja");
});

test("first usable track when nothing else matches", () => {
  assert.equal(pickTrack(manifest([track("de", "simplesdh")], []), "bg").lang, "de");
});

test("skips none, forced and unsupported tracks", () => {
  const m = manifest([
    track("bg", "webvtt-lssdh-ios8", { isForcedNarrative: true }),
    track("en", "dfxp-ls-sdh", { isNoneTrack: true }),
    track("en", "nflx-cmisc"),
  ]);
  assert.equal(pickTrack(m, "bg"), null);
});

test("prefers vtt over ttml and subtitles over closed captions", () => {
  const both = track("en", "dfxp-ls-sdh");
  both.ttDownloadables["webvtt-lssdh-ios8"] = { downloadUrls: { a: "https://cdn/en.vtt" } };
  const cc = track("en", "webvtt-lssdh-ios8", { rawTrackType: "closedcaptions" });
  const t = pickTrack(manifest([cc, both]), "de");
  assert.equal(t.formatKey, "webvtt-lssdh-ios8");
  assert.equal(t.url, "https://cdn/en.vtt");
});

test("accepts the urls[] downloadable shape", () => {
  const t = track("en", "imsc1.1");
  t.ttDownloadables = { "imsc1.1": { urls: [{ cdn_id: 1, url: "https://cdn/x.xml" }] } };
  assert.equal(pickTrack(manifest([t]), "en").url, "https://cdn/x.xml");
});

test("region variants match the base language", () => {
  assert.equal(pickTrack(manifest([track("pt-BR", "imsc1.1"), track("en", "imsc1.1")]), "pt").lang, "pt-BR");
  assert.equal(pickTrack(manifest([track("pt", "imsc1.1"), track("pt-BR", "imsc1.1")]), "pt-BR").lang, "pt-BR");
});

test("findManifest looks in result and nested objects, else null", () => {
  const m = manifest([track("en", "imsc1.1")]);
  assert.equal(findManifest({ result: m }), m);
  assert.equal(findManifest({ a: { result: m } }), m);
  assert.equal(findManifest(m), m);
  assert.equal(findManifest({ timedtexttracks: "nope" }), null);
  assert.equal(findManifest(42), null);
});
