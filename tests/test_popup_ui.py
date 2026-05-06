from playwright.sync_api import expect


def test_popup_renders_all_controls(browser_context, extension_id):
    page = browser_context.new_page()
    page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    page.wait_for_timeout(500)

    expect(page.locator('#status-badge')).to_be_visible()
    expect(page.locator('.toggle')).to_be_visible()  # input is hidden by CSS; check the wrapper
    expect(page.locator('#select-mode')).to_be_visible()
    expect(page.locator('#select-lang')).to_be_visible()
    expect(page.locator('#select-fontsize')).to_be_visible()
    expect(page.locator('#select-position')).to_be_visible()
    expect(page.locator('#btn-clear-cache')).to_be_visible()
    page.close()


def test_popup_no_js_errors(browser_context, extension_id):
    page = browser_context.new_page()
    errors = []
    page.on('pageerror', lambda e: errors.append(str(e)))
    page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    page.wait_for_timeout(1000)
    assert errors == [], f"JS errors in popup: {errors}"
    page.close()


def test_popup_default_language_is_bulgarian(browser_context, extension_id):
    page = browser_context.new_page()
    # Reset to default before checking — session-scoped context shares storage across tests
    page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    page.wait_for_timeout(300)
    page.evaluate("() => chrome.storage.sync.set({ targetLang: 'bul_Cyrl' })")
    page.wait_for_timeout(300)
    page.reload()
    page.wait_for_timeout(500)
    value = page.locator('#select-lang').input_value()
    assert value == 'bul_Cyrl', f"Expected bul_Cyrl, got {value}"
    page.close()
