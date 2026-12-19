// Isolated-world bridge between page-hook.js (window messages) and the service worker.
(function () {
  "use strict";
  const MARK = "__subtrans__";
  const toPage = (s) =>
    window.postMessage({ [MARK]: "ext", connected: !!s.connected, target: s.target || null, session: s.session || null }, location.origin);
  const toWorker = (m) => {
    try {
      return chrome.runtime.sendMessage(m).catch(() => null);
    } catch (_) {
      return Promise.resolve(null); // extension reloaded: this page keeps its old scripts
    }
  };

  window.addEventListener("message", (ev) => {
    if (ev.source !== window || !ev.data || ev.data[MARK] !== "page") return;
    toWorker({ kind: "to_app", msg: ev.data.msg });
  });
  chrome.runtime.onMessage.addListener((m) => {
    if (m && m.kind === "state") toPage(m);
  });
  toWorker({ kind: "hello_tab" }).then((s) => s && toPage(s));
})();
