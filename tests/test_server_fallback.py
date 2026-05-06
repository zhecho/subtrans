from playwright.sync_api import expect


def test_badge_falls_back_to_wasm_when_server_killed(browser_context, extension_id, native_server):
    page = browser_context.new_page()
    page.goto(f"chrome-extension://{extension_id}/popup/settings.html")

    badge = page.locator('#status-badge')
    for _ in range(40):
        if 'Native' in badge.inner_text():
            break
        page.wait_for_timeout(1000)

    native_server.terminate()
    native_server.wait()

    for _ in range(40):
        if 'WASM' in badge.inner_text():
            break
        page.wait_for_timeout(1000)
    else:
        raise AssertionError(f"Badge never fell back to WASM. Last: {badge.inner_text()}")

    expect(badge).to_have_class('badge-wasm')
    page.close()


def test_overlay_still_works_after_server_fallback(mock_netflix_page, native_server):
    native_server.terminate()
    native_server.wait()

    page = mock_netflix_page
    page.wait_for_timeout(2000)

    page.evaluate("""
        window.dispatchEvent(new CustomEvent('displayBulgarianSubtitle', {
            detail: { translation: 'Резервно WASM', originalText: 'Fallback WASM', startTime: 0, endTime: 3000, timestamp: Date.now() }
        }))
    """)
    overlay = page.locator('#netflix-bg-translator-overlay')
    expect(overlay).to_be_visible(timeout=3000)
    expect(overlay).to_contain_text('Резервно')
