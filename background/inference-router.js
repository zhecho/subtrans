import { WasmEngine } from './wasm-engine.js';
import { NativeClient } from './native-client.js';
import { Cache } from './cache.js';

const cache = new Cache(500);
const native = new NativeClient();

let _settings = {
    targetLang: 'bul_Cyrl',
    mode: 'auto',
    enabled: true,
    serverUrl: 'http://localhost:8765',
};

async function _loadSettings() {
    const stored = await chrome.storage.sync.get(_settings);
    _settings = { ..._settings, ...stored };
    native._url = _settings.serverUrl.replace(/^http/, 'ws') + '/ws';
    native._healthUrl = _settings.serverUrl + '/health';
}

async function _pollHealth() {
    await native.checkHealth();
    const badge = native.status.whisper && native.status.nllb
        ? 'native'
        : native.status.whisper
        ? 'native-asr-only'
        : 'wasm';
    chrome.storage.local.set({ inferenceBackend: badge, serverStatus: native.status });
}

chrome.alarms.create('healthPoll', { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name === 'healthPoll') _pollHealth();
});

(async () => {
    await _loadSettings();
    await _pollHealth();
    WasmEngine.init(); // errors handled internally; ready=false if WASM unavailable
})();

chrome.storage.onChanged.addListener(() => _loadSettings());

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (msg.target === 'offscreen') return false;

    if (msg.action === 'translate') {
        _handleTranslate(msg, sendResponse);
        return true;
    }
    if (msg.action === 'asr') {
        _handleASR(msg, sendResponse);
        return true;
    }
    if (msg.action === 'clearCache') {
        cache.clear();
        sendResponse({ ok: true });
    }
    if (msg.action === 'getStatus') {
        sendResponse({ backend: native.status, settings: _settings });
    }
});

async function _handleTranslate({ text, targetLang }, sendResponse) {
    const lang = targetLang || _settings.targetLang;
    const cached = cache.get(text, lang);
    if (cached) { sendResponse({ ok: true, translated: cached, fromCache: true }); return; }

    try {
        let translated;
        if (native.status.nllb) {
            translated = await native.translate(text, lang);
        } else {
            translated = await WasmEngine.translate(text, lang);
        }
        cache.set(text, lang, translated);
        sendResponse({ ok: true, translated });
    } catch (e) {
        sendResponse({ ok: false, error: e.message });
    }
}

async function _handleASR({ audio, sampleRate, captureStartVideoTime, targetLang }, sendResponse) {
    const lang = targetLang || _settings.targetLang;
    const audioArr = new Float32Array(audio);
    try {
        let segments;
        if (native.status.whisper) {
            segments = await native.asr(audioArr, sampleRate, lang);
        } else {
            const result = await WasmEngine.asr(audioArr, sampleRate);
            segments = await Promise.all(
                (result.chunks || []).map(async (chunk) => {
                    const translated = native.status.nllb
                        ? await native.translate(chunk.text, lang)
                        : await WasmEngine.translate(chunk.text, lang);
                    return {
                        start: chunk.timestamp[0],
                        end: chunk.timestamp[1],
                        text: chunk.text,
                        translated,
                    };
                })
            );
        }
        sendResponse({ ok: true, segments, captureStartVideoTime });
    } catch (e) {
        sendResponse({ ok: false, error: e.message });
    }
}
