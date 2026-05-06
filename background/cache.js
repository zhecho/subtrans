export class Cache {
    constructor(maxSize = 500) {
        this._max = maxSize;
        this._map = new Map();
    }

    key(text, targetLang) {
        return `${targetLang}:${text}`;
    }

    get(text, targetLang) {
        const k = this.key(text, targetLang);
        if (!this._map.has(k)) return null;
        const val = this._map.get(k);
        this._map.delete(k);
        this._map.set(k, val);
        return val;
    }

    set(text, targetLang, translated) {
        const k = this.key(text, targetLang);
        if (this._map.has(k)) this._map.delete(k);
        if (this._map.size >= this._max) {
            this._map.delete(this._map.keys().next().value);
        }
        this._map.set(k, translated);
    }

    clear() {
        this._map.clear();
    }

    get size() {
        return this._map.size;
    }
}
