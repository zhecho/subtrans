import { pipeline, env } from './transformers.min.js';

env.allowRemoteModels = true;
env.allowLocalModels = false;
env.useBrowserCache = true;

let whisperPipe = null;
let nllbPipe = null;
let modelsReady = false;

async function loadModels(progressCallback) {
    // Load models individually so a failure in one doesn't block the other.
    // blob: workers are blocked by MV3 CSP — WASM may fall back to single-threaded mode.
    try {
        whisperPipe = await pipeline(
            'automatic-speech-recognition',
            'onnx-community/whisper-base',
            { dtype: 'q8', device: 'wasm', progress_callback: progressCallback }
        );
    } catch (e) {
        console.warn('[offscreen] Whisper load failed:', e.message);
    }
    try {
        nllbPipe = await pipeline(
            'translation',
            'Xenova/nllb-200-distilled-600M',
            { dtype: 'q8', device: 'wasm', progress_callback: progressCallback }
        );
    } catch (e) {
        console.warn('[offscreen] NLLB load failed:', e.message);
    }
    modelsReady = !!(whisperPipe && nllbPipe);
}

async function translate(text, targetLang) {
    if (!nllbPipe) throw new Error('NLLB model not loaded');
    const result = await nllbPipe(text, {
        src_lang: 'eng_Latn',
        tgt_lang: targetLang,
        max_new_tokens: 300,
    });
    return result[0].translation_text;
}

async function asr(audioFloat32, sampleRate) {
    if (!whisperPipe) throw new Error('Whisper model not loaded');
    const result = await whisperPipe(audioFloat32, {
        sampling_rate: sampleRate,
        return_timestamps: true,
        chunk_length_s: 30,
        stride_length_s: 5,
    });
    return result;
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (msg.target !== 'offscreen') return false;

    (async () => {
        try {
            if (msg.type === 'load_models') {
                await loadModels((progress) => {
                    chrome.runtime.sendMessage({
                        type: 'model_progress',
                        progress,
                        target: 'background',
                    });
                });
                sendResponse({ ok: true });

            } else if (msg.type === 'translate') {
                const translated = await translate(msg.text, msg.targetLang);
                sendResponse({ ok: true, translated });

            } else if (msg.type === 'asr') {
                const audioData = new Float32Array(msg.audio);
                const result = await asr(audioData, msg.sampleRate);
                sendResponse({ ok: true, result });

            } else {
                sendResponse({ ok: false, error: 'Unknown message type' });
            }
        } catch (e) {
            sendResponse({ ok: false, error: e.message });
        }
    })();

    return true;
});
