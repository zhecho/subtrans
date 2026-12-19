// Subtrans Link: one WebSocket to the Subtrans app on this Mac. Forwards page messages to it, and
// its config and the connection state to the Netflix tabs. Reconnects with backoff 1, 2, 4 … 30 s. While connected
// it pings every 20 s: Chrome (116+) keeps a service worker alive only while its WebSocket is
// active, and during a long pause the page sends nothing.
"use strict";
const APP_URL = "ws://127.0.0.1:47321";
const PROTOCOL = 1;
const KEEPALIVE_MS = 20000;
const VERSION = chrome.runtime.getManifest().version;

let ws = null;
let connected = false;
let target = null;
let backoffMs = 1000;
let retryTimer = null;
let keepalive = null;
let session = null; // new for every connection: pages resend their track and clock when it changes
let opens = 0;
const tabs = new Set();

// Chrome stops an idle worker and starts a fresh one, which knows no tabs, and a paused page
// sends nothing: so look the Netflix tabs up as well.
async function broadcast() {
  try {
    for (const t of await chrome.tabs.query({ url: ["*://*.netflix.com/*"] })) {
      if (t.id != null) tabs.add(t.id);
    }
  } catch (_) {}
  for (const id of tabs) {
    chrome.tabs.sendMessage(id, { kind: "state", connected, target, session }).catch(() => tabs.delete(id));
  }
}

function scheduleRetry() {
  if (retryTimer) return;
  retryTimer = setTimeout(() => {
    retryTimer = null;
    connect();
  }, backoffMs);
  backoffMs = Math.min(backoffMs * 2, 30000);
}

function connect() {
  if (ws || retryTimer) return;
  let sock;
  try {
    sock = new WebSocket(APP_URL);
  } catch (_) {
    scheduleRetry();
    return;
  }
  ws = sock;
  sock.onopen = () => {
    connected = true;
    session = `${Date.now()}-${++opens}`;
    backoffMs = 1000;
    sock.send(JSON.stringify({ type: "hello", protocol: PROTOCOL, version: VERSION }));
    keepalive = setInterval(() => sock.send(JSON.stringify({ type: "ping" })), KEEPALIVE_MS);
    broadcast();
  };
  sock.onmessage = (ev) => {
    let m;
    try {
      m = JSON.parse(ev.data);
    } catch (_) {
      return;
    }
    if (m && m.type === "config" && typeof m.target_lang === "string") {
      target = m.target_lang;
      broadcast();
      if (typeof m.link_version === "string" && m.link_version !== VERSION) updateTo(m.link_version);
    }
  };
  sock.onclose = () => {
    ws = null;
    clearInterval(keepalive);
    keepalive = null;
    const was = connected;
    connected = false;
    if (was) broadcast();
    scheduleRetry();
  };
  sock.onerror = () => {}; // onclose follows
}

// The app was built with another Subtrans Link version. Loaded unpacked, reload from the folder,
// which holds the version after a `git pull`; only once per version, in case Chrome loads it from
// another folder. From the Web Store, ask the store for the update.
async function updateTo(expected) {
  try {
    const self = await chrome.management.getSelf();
    if (self.installType !== "development") {
      await chrome.runtime.requestUpdateCheck();
      return;
    }
    const { reloadTriedFor } = await chrome.storage.local.get("reloadTriedFor");
    if (reloadTriedFor === expected) return;
    await chrome.storage.local.set({ reloadTriedFor: expected });
    chrome.runtime.reload();
  } catch (_) {}
}

// After an update the scripts in open Netflix tabs belong to the old version and can no longer
// reach this worker: reload those tabs.
chrome.runtime.onInstalled.addListener(async ({ reason }) => {
  if (reason !== "update") return;
  try {
    for (const t of await chrome.tabs.query({ url: ["*://*.netflix.com/*"] })) {
      if (t.id != null) chrome.tabs.reload(t.id);
    }
  } catch (_) {}
});

chrome.runtime.onMessage.addListener((m, sender, sendResponse) => {
  if (sender.tab && sender.tab.id != null) tabs.add(sender.tab.id);
  if (!m) return;
  if (m.kind === "hello_tab") {
    connect();
    sendResponse({ connected, target, session });
  } else if (m.kind === "to_app") {
    connect();
    if (connected && ws) ws.send(JSON.stringify(m.msg));
  }
});

connect();
