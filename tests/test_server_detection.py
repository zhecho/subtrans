from playwright.sync_api import expect


def test_badge_turns_green_when_server_running(browser_context, extension_id, native_server):
    page = browser_context.new_page()
    page.goto(f"chrome-extension://{extension_id}/popup/settings.html")

    badge = page.locator('#status-badge')
    for _ in range(40):
        text = badge.inner_text()
        if 'Native' in text:
            break
        page.wait_for_timeout(1000)
    else:
        raise AssertionError(f"Badge never went Native. Last value: {badge.inner_text()}")

    expect(badge).to_have_class('badge-native')
    page.close()


def test_server_health_endpoint_responds(native_server):
    import requests
    r = requests.get("http://127.0.0.1:8765/health", timeout=5)
    assert r.status_code == 200
    data = r.json()
    assert data["whisper"] is True
    assert data["nllb"] is True
    assert "large-v3-turbo" in data["whisper_model"]
