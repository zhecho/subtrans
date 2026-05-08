const OFFSCREEN_URL = chrome.runtime.getURL('offscreen/offscreen.html');

async function _ensureOffscreen() {
    const contexts = await chrome.runtime.getContexts({
        contextTypes: ['OFFSCREEN_DOCUMENT'],
    });
    if (contexts.length === 0) {
        await chrome.offscreen.createDocument({
            url: OFFSCREEN_URL,
            reasons: ['WORKERS'],
            justification: 'Run Transformers.js WASM/WebGPU inference',
        });
    }
}

function _sendToOffscreen(msg) {
    return new Promise((resolve, reject) => {
        chrome.runtime.sendMessage({ ...msg, target: 'offscreen' }, (response) => {
            if (chrome.runtime.lastError) {
                reject(new Error(chrome.runtime.lastError.message));
            } else if (!response?.ok) {
                reject(new Error(response?.error || 'Offscreen error'));
            } else {
                resolve(response);
            }
        });
    });
}

export const WasmEngine = {
    ready: false,

    async init() {
        try {
            await _ensureOffscreen();
            const resp = await _sendToOffscreen({ type: 'load_models' });
            this.ready = resp.ok;
        } catch (e) {
            // WASM unavailable (MV3 CSP restriction or model load failure).
            // Native server will be used instead — this is not an error condition.
            this.ready = false;
        }
        return this.ready;
    },

    async translate(text, targetLang) {
        if (!this.ready) throw new Error('WASM engine not available');
        await _ensureOffscreen();
        const resp = await _sendToOffscreen({ type: 'translate', text, targetLang });
        return resp.translated;
    },

    async asr(audioFloat32Array, sampleRate) {
        if (!this.ready) throw new Error('WASM engine not available');
        await _ensureOffscreen();
        const resp = await _sendToOffscreen({
            type: 'asr',
            audio: Array.from(audioFloat32Array),
            sampleRate,
        });
        return resp.result;
    },
};
