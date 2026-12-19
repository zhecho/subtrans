// Unit tests for sw.js (the helper's service worker): `node --test helper/`
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

// Runs sw.js against fake Chrome, WebSocket and timer APIs; returns handles to drive it.
function load({ netflixTabs = [] } = {}) {
  const sockets = [];
  const intervals = [];
  const toTabs = [];
  const timers = [];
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
      runtime: { onMessage: { addListener: () => {} } },
      tabs: {
        sendMessage: (id, m) => { toTabs.push({ id, m }); return Promise.resolve(); },
        query: (q) => Promise.resolve(q.url ? netflixTabs.map((id) => ({ id })) : []),
      },
    },
  };
  vm.runInNewContext(readFileSync(new URL("./sw.js", import.meta.url), "utf8"), ctx);
  return { sockets, intervals, toTabs, timers };
}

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
