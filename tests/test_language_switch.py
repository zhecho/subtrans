from playwright.sync_api import expect


def test_switching_language_updates_storage(browser_context, extension_id):
    page = browser_context.new_page()
    page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    page.wait_for_timeout(500)

    page.select_option('#select-lang', 'deu_Latn')
    page.wait_for_timeout(300)

    stored = page.evaluate("() => new Promise(r => chrome.storage.sync.get(['targetLang'], r))")
    assert stored.get('targetLang') == 'deu_Latn', f"Got: {stored}"
    page.close()


def test_language_switch_affects_overlay(mock_netflix_page, native_server, browser_context, extension_id):
    """Requires native server — translation via netflixSubtitleExtracted should show overlay."""
    settings_page = browser_context.new_page()
    settings_page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    settings_page.select_option('#select-lang', 'deu_Latn')
    settings_page.wait_for_timeout(500)
    settings_page.close()

    page = mock_netflix_page
    page.wait_for_timeout(500)
    page.evaluate("""
        window.dispatchEvent(new CustomEvent('netflixSubtitleExtracted', {
            detail: { text: 'Good morning', startTime: 0, endTime: 3000, timestamp: Date.now() }
        }))
    """)
    overlay = page.locator('#netflix-bg-translator-overlay')
    expect(overlay).to_be_visible(timeout=10000)
    text = overlay.inner_text()
    assert len(text) > 0, f"Overlay text: {text}"
