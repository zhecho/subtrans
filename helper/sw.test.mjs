// Unit tests for sw.js (the helper's service worker): `node --test helper/`
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

// Runs sw.js against fake Chrome, WebSocket and timer APIs; returns handles to drive it.
function load({ netflixTabs = [], version = "0.2.0", installType = "development", stored = {} } = {}) {
  const sockets = [];
  const intervals = [];
  const toTabs = [];
  const timers = [];
  const calls = { reload: 0, updateCheck: 0, reloadedTabs: [] };
  const listeners = {};
  const storage = { ...stored };
  class FakeSocket {
    constructor(url) { this.url = url; this.sent = []; sockets.push(this); }
    send(data) { this.sent.push(JSON.parse(data)); }
  }
  const ctx = {
    WebSocket: FakeSocket,
    setTimeout: (fn) => { timers.push(fn); return timers.length; },
    clearTimeout: () => {},
    setInterval: (fn, ms) => { intervals.push({ fn, ms, live: true }); return intervals.length; },
    clearInterval: (id) => { if (intervals[id - 1]) intervals[id - 1].live = false; },
    chrome: {
      runtime: {
        onMessage: { addListener: () => {} },
        onInstalled: { addListener: (fn) => { listeners.installed = fn; } },
        getManifest: () => ({ version }),
        reload: () => { calls.reload++; },
        requestUpdateCheck: () => { calls.updateCheck++; return Promise.resolve({ status: "no_update" }); },
      },
      management: { getSelf: () => Promise.resolve({ installType }) },
      storage: {
        local: {
          get: (k) => Promise.resolve(k in storage ? { [k]: storage[k] } : {}),
          set: (o) => { Object.assign(storage, o); return Promise.resolve(); },
        },
      },
      tabs: {
        sendMessage: (id, m) => { toTabs.push({ id, m }); return Promise.resolve(); },
        query: (q) => Promise.resolve(q.url ? netflixTabs.map((id) => ({ id })) : []),
        reload: (id) => { calls.reloadedTabs.push(id); return Promise.resolve(); },
      },
    },
  };
  vm.runInNewContext(readFileSync(new URL("./sw.js", import.meta.url), "utf8"), ctx);
  return { sockets, intervals, toTabs, timers, calls, listeners, storage };
}

const config = (ws, link_version) => ws.onmessage({ data: JSON.stringify({ type: "config", target_lang: "bg", link_version }) });

const settle = () => new Promise((r) => setImmediate(r));

test("after Chrome restarts the worker it finds the Netflix tabs itself", async () => {
  // A restarted worker has no tab list, and a paused page says nothing: it must look them up.
  const { sockets, toTabs } = load({ netflixTabs: [7] });
  sockets[0].onopen();
  await settle();
  const sent = toTabs.filter((t) => t.id === 7 && t.m.kind === "state");
  assert.equal(sent.length, 1);
  assert.equal(sent[0].m.connected, true);
});

test("every connection has its own session, so pages resend after any reconnect", async () => {
  // A page that never heard the old connection drop still sees the new session and resends.
  const { sockets, toTabs, timers } = load({ netflixTabs: [7] });
  sockets[0].onopen();
  await settle();
  const first = toTabs.at(-1).m.session;
  assert.ok(first);
  sockets[0].onclose();
  timers.at(-1)(); // the retry
  sockets[1].onopen();
  await settle();
  const second = toTabs.at(-1).m;
  assert.equal(second.connected, true);
  assert.ok(second.session && second.session !== first, `${second.session} vs ${first}`);
});

test("pings the app every 20 s while connected so Chrome keeps the worker alive", () => {
  const { sockets, intervals } = load();
  const ws = sockets[0];
  ws.onopen();
  const live = intervals.filter((i) => i.live);
  assert.equal(live.length, 1);
  assert.ok(live[0].ms <= 20000, `interval ${live[0].ms} ms is longer than Chrome's 30 s idle limit allows`);
  live[0].fn();
  assert.deepEqual(ws.sent.at(-1), { type: "ping" });
});

test("stops pinging when the socket closes", () => {
  const { sockets, intervals } = load();
  sockets[0].onopen();
  sockets[0].onclose();
  assert.equal(intervals.filter((i) => i.live).length, 0);
});

test("hello tells the app which Subtrans Link version runs", () => {
  const { sockets } = load({ version: "0.2.0" });
  sockets[0].onopen();
  assert.deepEqual(sockets[0].sent[0], { type: "hello", protocol: 1, version: "0.2.0" });
});

test("an unpacked Subtrans Link of another version reloads itself from its folder, once", async () => {
  const first = load({ version: "0.2.0" });
  first.sockets[0].onopen();
  config(first.sockets[0], "0.3.0");
  await settle();
  assert.equal(first.calls.reload, 1);
  assert.equal(first.storage.reloadTriedFor, "0.3.0");
  // Chrome loads it from a folder that still holds 0.2.0: no second reload, no loop.
  const again = load({ version: "0.2.0", stored: first.storage });
  again.sockets[0].onopen();
  config(again.sockets[0], "0.3.0");
  await settle();
  assert.equal(again.calls.reload, 0);
});

test("the expected version, or none, changes nothing", async () => {
  const { sockets, calls } = load({ version: "0.2.0" });
  sockets[0].onopen();
  config(sockets[0], "0.2.0");
  config(sockets[0], undefined);
  await settle();
  assert.equal(calls.reload, 0);
});

test("a Web Store install asks the store for the update instead of reloading", async () => {
  const { sockets, calls } = load({ version: "0.2.0", installType: "normal" });
  sockets[0].onopen();
  config(sockets[0], "0.3.0");
  await settle();
  assert.equal(calls.reload, 0);
  assert.equal(calls.updateCheck, 1);
});

test("after an update the open Netflix tabs reload, so they run the new version", async () => {
  const { listeners, calls } = load({ netflixTabs: [7, 9] });
  listeners.installed({ reason: "install" });
  await settle();
  assert.deepEqual(calls.reloadedTabs, []);
  listeners.installed({ reason: "update" });
  await settle();
  assert.deepEqual(calls.reloadedTabs, [7, 9]);
});
