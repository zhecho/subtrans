class PCMProcessor extends AudioWorkletProcessor {
    constructor() {
        super();
        this._chunkSamples = 16000 * 15;
        this._bufSize = 16000 * 30;
        this._ring = new Float32Array(this._bufSize);
        this._writePos = 0;
        this._sinceLastChunk = 0;
    }

    process(inputs) {
        const channel = inputs[0]?.[0];
        if (!channel) return true;

        for (let i = 0; i < channel.length; i++) {
            this._ring[this._writePos % this._bufSize] = channel[i];
            this._writePos++;
        }
        this._sinceLastChunk += channel.length;

        if (this._sinceLastChunk >= this._chunkSamples) {
            const start = this._writePos - this._chunkSamples;
            const chunk = new Float32Array(this._chunkSamples);
            for (let i = 0; i < this._chunkSamples; i++) {
                chunk[i] = this._ring[(start + i) % this._bufSize];
            }
            this._sinceLastChunk -= this._chunkSamples;
            this.port.postMessage({ chunk }, [chunk.buffer]);
        }
        return true;
    }
}

registerProcessor('pcm-processor', PCMProcessor);
