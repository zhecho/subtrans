from playwright.sync_api import expect


def test_switching_to_asr_mode_updates_storage(browser_context, extension_id):
    """Setting mode=asr is persisted to storage (AudioCapture attaches on real video only)."""
    page = browser_context.new_page()
    page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    page.select_option('#select-mode', 'asr')
    page.wait_for_timeout(300)
    stored = page.evaluate("() => new Promise(r => chrome.storage.sync.get(['mode'], r))")
    assert stored.get('mode') == 'asr', f"Got: {stored}"
    page.close()


def test_switching_to_subtitles_only_detaches_audio(mock_netflix_page, browser_context, extension_id):
    settings_page = browser_context.new_page()
    settings_page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    settings_page.select_option('#select-mode', 'subtitles')
    settings_page.wait_for_timeout(500)
    settings_page.close()

    page = mock_netflix_page
    page.wait_for_timeout(1000)

    audio_attached = page.evaluate("() => window.__audioCapture?.attached || false")
    assert not audio_attached, "AudioCapture should be detached in subtitles-only mode"
