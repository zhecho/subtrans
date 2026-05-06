class AudioCapture {
    constructor() {
        this._ctx = null;
        this._workletNode = null;
        this._source = null;
        this._chunkStartVideoTime = 0;
        this._attached = false;
    }

    async attach(video) {
        if (this._attached) return;
        this._ctx = new AudioContext({ sampleRate: 16000 });
        await this._ctx.audioWorklet.addModule(
            chrome.runtime.getURL('worklets/pcm-processor.js')
        );
        this._source = this._ctx.createMediaElementSource(video);
        this._workletNode = new AudioWorkletNode(this._ctx, 'pcm-processor');

        this._source.connect(this._ctx.destination);
        this._source.connect(this._workletNode);

        this._chunkStartVideoTime = video.currentTime;

        this._workletNode.port.onmessage = ({ data }) => {
            const trimmed = this._applyVAD(data.chunk);
            const captureStartVideoTime = this._chunkStartVideoTime;
            this._chunkStartVideoTime = video.currentTime;

            chrome.storage.sync.get(['targetLang'], ({ targetLang }) => {
                chrome.runtime.sendMessage({
                    action: 'asr',
                    audio: Array.from(trimmed),
                    sampleRate: 16000,
                    captureStartVideoTime,
                    targetLang: targetLang || 'bul_Cyrl',
                }, (response) => {
                    if (response?.ok && response.segments?.length) {
                        window.dispatchEvent(new CustomEvent('asrSegmentsReady', {
                            detail: {
                                segments: response.segments,
                                captureStartVideoTime: response.captureStartVideoTime,
                            },
                        }));
                    }
                });
            });
        };

        this._attached = true;
    }

    _applyVAD(chunk) {
        const scanWindow = Math.min(16000 * 3, chunk.length);
        const threshold = 0.01;

        for (let i = chunk.length - scanWindow; i < chunk.length; i++) {
            if (Math.abs(chunk[i]) < threshold) {
                return chunk.slice(0, i);
            }
        }
        return chunk;
    }

    detach() {
        if (!this._attached) return;
        this._workletNode?.disconnect();
        this._source?.disconnect();
        this._ctx?.suspend();
        this._attached = false;
    }

    get attached() { return this._attached; }
}

window.__audioCapture = new AudioCapture();
