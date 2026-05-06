/**
 * Netflix Page Injector Script
 * This script runs in the page context to intercept Netflix subtitle data
 */

(function() {
    const originalPush = Array.prototype.push;
    let subtitleExtractor = null;

    // Signal to content script that we're ready
    window.addEventListener('load', () => {
        window.dispatchEvent(new CustomEvent('netflixSubtitleExtractorReady'));
    });

    Array.prototype.push = function(...args) {
        // Check if this is Netflix subtitle data
        if (args.length > 0 && args[0] && typeof args[0] === 'object') {
            const item = args[0];

            // Netflix subtitle objects have specific structure
            if (item.blocks && Array.isArray(item.blocks) &&
                item.startTime !== undefined && item.endTime !== undefined) {

                // Extract text from subtitle blocks
                const subtitleText = item.blocks
                    .map(block => block.text || '')
                    .join(' ')
                    .trim();

                if (subtitleText) {
                    // Send subtitle data to content script
                    window.dispatchEvent(new CustomEvent('netflixSubtitleExtracted', {
                        detail: {
                            text: subtitleText,
                            startTime: item.startTime,
                            endTime: item.endTime,
                            timestamp: Date.now()
                        }
                    }));
                }
            }
        }

        return originalPush.apply(this, args);
    };

    console.log('[Netflix BG Translator] Subtitle interceptor injected');
})();
