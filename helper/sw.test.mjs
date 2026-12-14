// Unit tests for sw.js (the helper's service worker): `node --test helper/`
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

// Runs sw.js against fake Chrome, WebSocket and timer APIs; returns handles to drive it.
function load() {
  const sockets = [];
  const intervals = [];
  class FakeSocket {
    constructor(url) { this.url = url; this.sent = []; sockets.push(this); }
    send(data) { this.sent.push(JSON.parse(data)); }
  }
  const ctx = {
    WebSocket: FakeSocket,
    setTimeout: () => 0,
    clearTimeout: () => {},
    setInterval: (fn, ms) => { intervals.push({ fn, ms, live: true }); return intervals.length; },
    clearInterval: (id) => { if (intervals[id - 1]) intervals[id - 1].live = false; },
    chrome: { runtime: { onMessage: { addListener: () => {} } }, tabs: { sendMessage: () => Promise.resolve() } },
  };
  vm.runInNewContext(readFileSync(new URL("./sw.js", import.meta.url), "utf8"), ctx);
  return { sockets, intervals };
}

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
