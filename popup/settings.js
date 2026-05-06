const DEFAULTS = {
    enabled: true, mode: 'auto', targetLang: 'bul_Cyrl',
    fontSize: 18, position: 'bottom-center', opacity: 1.0,
};

function updateBadge(backend) {
    const badge = document.getElementById('status-badge');
    if (backend === 'native') {
        badge.className = 'badge badge-native';
        badge.textContent = '● Native (large-v3-turbo)';
    } else if (backend === 'native-asr-only') {
        badge.className = 'badge badge-partial';
        badge.textContent = '◐ Native (ASR only)';
    } else {
        badge.className = 'badge badge-wasm';
        badge.textContent = '○ WASM (whisper-base)';
    }
}

async function loadState() {
    const state = await chrome.storage.sync.get(DEFAULTS);
    document.getElementById('toggle-enabled').checked = state.enabled;
    document.getElementById('select-mode').value = state.mode;
    document.getElementById('select-lang').value = state.targetLang;
    document.getElementById('select-fontsize').value = state.fontSize;
    document.getElementById('select-position').value = state.position;
    document.getElementById('range-opacity').value = state.opacity;

    const local = await chrome.storage.local.get(['inferenceBackend']);
    updateBadge(local.inferenceBackend || 'wasm');
}

function save(patch) {
    chrome.storage.sync.set(patch);
}

document.getElementById('toggle-enabled').addEventListener('change', e =>
    save({ enabled: e.target.checked }));
document.getElementById('select-mode').addEventListener('change', e =>
    save({ mode: e.target.value }));
document.getElementById('select-lang').addEventListener('change', e =>
    save({ targetLang: e.target.value }));
document.getElementById('select-fontsize').addEventListener('change', e =>
    save({ fontSize: parseInt(e.target.value) }));
document.getElementById('select-position').addEventListener('change', e =>
    save({ position: e.target.value }));
document.getElementById('range-opacity').addEventListener('input', e =>
    save({ opacity: parseFloat(e.target.value) }));
document.getElementById('btn-clear-cache').addEventListener('click', () =>
    chrome.runtime.sendMessage({ action: 'clearCache' }));

chrome.storage.onChanged.addListener((changes) => {
    if (changes.inferenceBackend) updateBadge(changes.inferenceBackend.newValue);
});

loadState();
