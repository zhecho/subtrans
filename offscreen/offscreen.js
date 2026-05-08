// Transformers.js requires dynamically imported ONNX Runtime files from CDN,
// which MV3 CSP blocks. WASM inference is disabled until the ORT files are
// bundled locally. Use the native server (server/start.sh) for inference.
//
// To re-enable: download all ort-wasm-* files locally and configure
// env.backends.onnx.wasm.wasmPaths to point to chrome.runtime.getURL('offscreen/').

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (msg.target !== 'offscreen') return false;
    sendResponse({ ok: false, error: 'WASM inference unavailable — use native server (server/start.sh)' });
    return false;
});
