export class NativeClient {
    constructor(serverUrl = 'http://localhost:8765') {
        this._url = serverUrl.replace(/^http/, 'ws') + '/ws';
        this._healthUrl = serverUrl + '/health';
        this._ws = null;
        this._pending = new Map();
        this.status = { whisper: false, nllb: false };
    }

    async checkHealth() {
        try {
            const resp = await fetch(this._healthUrl, { signal: AbortSignal.timeout(2000) });
            if (!resp.ok) { this.status = { whisper: false, nllb: false }; return; }
            this.status = await resp.json();
        } catch {
            this.status = { whisper: false, nllb: false };
        }
    }

    async connect() {
        if (this._ws?.readyState === WebSocket.OPEN) return;
        return new Promise((resolve, reject) => {
            this._ws = new WebSocket(this._url);
            this._ws.onopen = () => resolve();
            this._ws.onerror = () => reject(new Error('WebSocket connection failed'));
            this._ws.onclose = () => {
                for (const [, { reject: rej }] of this._pending) {
                    rej(new Error('WebSocket closed'));
                }
                this._pending.clear();
                this._ws = null;
            };
            this._ws.onmessage = ({ data }) => {
                const msg = JSON.parse(data);
                const pending = this._pending.get(msg.id);
                if (pending) {
                    this._pending.delete(msg.id);
                    pending.resolve(msg);
                }
            };
        });
    }

    _send(msg) {
        return new Promise((resolve, reject) => {
            this._pending.set(msg.id, { resolve, reject });
            this._ws.send(JSON.stringify(msg));
        });
    }

    async translate(text, targetLang) {
        await this.connect();
        const id = crypto.randomUUID();
        const resp = await this._send({ id, type: 'translate', text, target_lang: targetLang });
        return resp.translated;
    }

    async asr(audioFloat32Array, sampleRate, targetLang) {
        await this.connect();
        const id = crypto.randomUUID();
        const hex = Array.from(new Uint8Array(audioFloat32Array.buffer))
            .map(b => b.toString(16).padStart(2, '0')).join('');
        const resp = await this._send({
            id,
            type: 'asr',
            audio: hex,
            sample_rate: sampleRate,
            target_lang: targetLang,
        });
        return resp.segments;
    }
}
