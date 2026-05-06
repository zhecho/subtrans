class BulgarianSubtitleOverlay {
    constructor() {
        this.overlay = null;
        this.hideTimeout = null;
        this._scheduled = [];
        this._rafId = null;
        this.settings = {
            enabled: true,
            fontSize: 18,
            fontFamily: 'Arial, sans-serif',
            backgroundColor: 'rgba(0, 0, 0, 0.8)',
            textColor: '#ffffff',
            position: 'bottom-center',
            verticalOffset: 120,
            maxWidth: '80%',
            borderRadius: 5,
            padding: 10,
            fadeAnimation: true,
        };
        this._init();
    }

    async _init() {
        await this._loadSettings();
        this._createOverlay();

        window.addEventListener('displayBulgarianSubtitle', (e) => {
            if (this.settings.enabled) this._displayNow(e.detail.translation);
        });

        window.addEventListener('asrSegmentsReady', (e) => {
            if (!this.settings.enabled) return;
            const { segments, captureStartVideoTime } = e.detail;
            for (const seg of segments) {
                this._scheduleSubtitle(
                    seg.translated,
                    captureStartVideoTime + seg.start,
                    captureStartVideoTime + seg.end
                );
            }
        });

        document.addEventListener('seeked', () => this._cancelScheduled(), true);

        chrome.runtime.onMessage.addListener((msg, _s, sendResponse) => {
            if (msg.action === 'updateOverlaySettings') {
                this._updateSettings(msg.settings);
                sendResponse({ ok: true });
            }
        });
    }

    async _loadSettings() {
        return new Promise((resolve) => {
            chrome.storage.sync.get(Object.keys(this.settings), (result) => {
                this.settings = { ...this.settings, ...result };
                resolve();
            });
        });
    }

    _createOverlay() {
        this.overlay = document.createElement('div');
        this.overlay.id = 'netflix-bg-translator-overlay';
        this._applyStyles();
        this.overlay.style.display = 'none';
        document.body.appendChild(this.overlay);
    }

    _applyStyles() {
        if (!this.overlay) return;
        const pos = this._positionCSS();
        this.overlay.style.cssText = `
            position: fixed; z-index: 99999;
            font-size: ${this.settings.fontSize}px;
            font-family: ${this.settings.fontFamily};
            background: ${this.settings.backgroundColor};
            color: ${this.settings.textColor};
            border-radius: ${this.settings.borderRadius}px;
            padding: ${this.settings.padding}px;
            max-width: ${this.settings.maxWidth};
            text-align: center; word-wrap: break-word;
            box-shadow: 0 2px 8px rgba(0,0,0,0.3);
            pointer-events: none; line-height: 1.4;
            ${pos}
            ${this.settings.fadeAnimation ? 'transition: opacity 0.3s ease-in-out;' : ''}
        `;
    }

    _positionCSS() {
        const { position, verticalOffset } = this.settings;
        const v = verticalOffset;
        const map = {
            'top-center':    `top:${v}px;left:50%;transform:translateX(-50%);`,
            'middle-center': `top:50%;left:50%;transform:translate(-50%,-50%);`,
            'bottom-center': `bottom:${v}px;left:50%;transform:translateX(-50%);`,
        };
        return map[position] || map['bottom-center'];
    }

    _displayNow(text) {
        if (!this.overlay) return;
        if (this.hideTimeout) { clearTimeout(this.hideTimeout); this.hideTimeout = null; }
        this.overlay.textContent = text;
        this.overlay.style.display = 'block';
        if (this.settings.fadeAnimation) {
            this.overlay.style.opacity = '0';
            requestAnimationFrame(() => { this.overlay.style.opacity = '1'; });
        }
        this.hideTimeout = setTimeout(() => this._hide(), 3000);
    }

    _scheduleSubtitle(text, displayAt, hideAt) {
        this._scheduled.push({ text, displayAt, hideAt });
        if (!this._rafId) this._rafId = requestAnimationFrame(() => this._tick());
    }

    _tick() {
        this._rafId = null;
        const video = document.querySelector('video');
        if (!video || !this._scheduled.length) return;
        const t = video.currentTime;
        const due = this._scheduled.filter(s => s.displayAt <= t && s.hideAt > t);
        const upcoming = this._scheduled.filter(s => s.displayAt > t);
        this._scheduled = upcoming;
        if (due.length) {
            this._displayNow(due[due.length - 1].text);
        }
        if (upcoming.length) {
            this._rafId = requestAnimationFrame(() => this._tick());
        }
    }

    _cancelScheduled() {
        this._scheduled = [];
        if (this._rafId) { cancelAnimationFrame(this._rafId); this._rafId = null; }
        this._hide();
    }

    _hide() {
        if (!this.overlay) return;
        if (this.settings.fadeAnimation) {
            this.overlay.style.opacity = '0';
            setTimeout(() => { this.overlay.style.display = 'none'; }, 300);
        } else {
            this.overlay.style.display = 'none';
        }
    }

    _updateSettings(newSettings) {
        this.settings = { ...this.settings, ...newSettings };
        this._applyStyles();
        chrome.storage.sync.set(newSettings);
    }
}

window.__subtitleOverlay = new BulgarianSubtitleOverlay();
