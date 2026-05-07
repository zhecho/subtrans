(function () {
    'use strict';

    let _subtitlesSeen = false;
    const _audio = window.__audioCapture;

    function _loadSettings(cb) {
        chrome.storage.sync.get(['mode', 'enabled', 'targetLang'], cb);
    }

    function _injectPageScript() {
        const script = document.createElement('script');
        script.src = chrome.runtime.getURL('content-scripts/netflix-page-injector.js');
        script.onload = () => script.remove();
        (document.head || document.documentElement).appendChild(script);
    }

    window.addEventListener('netflixSubtitleExtracted', (e) => {
        _subtitlesSeen = true;
        const { text, startTime, endTime } = e.detail;
        _loadSettings(({ mode, enabled, targetLang }) => {
            if (!enabled) return;
            if (mode === 'asr') return;
            chrome.runtime.sendMessage(
                { action: 'translate', text, targetLang: targetLang || 'bul_Cyrl' },
                (resp) => {
                    if (!resp?.ok) return;
                    window.dispatchEvent(new CustomEvent('displayBulgarianSubtitle', {
                        detail: {
                            translation: resp.translated,
                            originalText: text,
                            startTime,
                            endTime,
                            timestamp: Date.now(),
                        },
                    }));
                }
            );
        });
    });

    function _onVideoPlay(video) {
        _loadSettings(({ mode, enabled }) => {
            if (!enabled) return;
            const useASR = mode === 'asr' || (mode === 'auto' && !_subtitlesSeen);
            if (useASR && !_audio.attached) {
                _audio.attach(video).catch(console.error);
            } else if (!useASR && _audio.attached) {
                _audio.detach();
            }
        });
    }

    function _observeVideoElement() {
        const existing = document.querySelector('video');
        if (existing) { _setupVideo(existing); return; }

        const observer = new MutationObserver(() => {
            const video = document.querySelector('video');
            if (video) { observer.disconnect(); _setupVideo(video); }
        });
        observer.observe(document.body || document.documentElement, { childList: true, subtree: true });
    }

    function _setupVideo(video) {
        setTimeout(() => {
            if (!_subtitlesSeen) {
                _loadSettings(({ mode }) => {
                    if (mode === 'auto') _audio.attach(video).catch(console.error);
                });
            }
        }, 5000);

        video.addEventListener('play', () => _onVideoPlay(video));
        video.addEventListener('pause', () => {
            if (_audio.attached) _audio.detach();
        });
    }

    chrome.storage.onChanged.addListener(() => {
        const video = document.querySelector('video');
        if (video) _onVideoPlay(video);
    });

    _injectPageScript();
    _observeVideoElement();
})();
