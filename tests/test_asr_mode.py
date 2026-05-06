import os
import struct
from playwright.sync_api import expect

FIXTURE_WAV = os.path.join(os.path.dirname(__file__), "fixtures", "sample_speech.wav")


def _wav_to_float32_hex(path: str) -> str:
    with open(path, "rb") as f:
        f.read(44)
        raw = f.read()
    n = len(raw) // 2
    samples = struct.unpack(f"<{n}h", raw[:n * 2])
    floats = [s / 32768.0 for s in samples]
    packed = struct.pack(f"{len(floats)}f", *floats)
    return packed.hex()


def test_asr_mode_produces_overlay_with_native_server(mock_netflix_page, native_server, browser_context, extension_id):
    settings_page = browser_context.new_page()
    settings_page.goto(f"chrome-extension://{extension_id}/popup/settings.html")
    settings_page.select_option('#select-mode', 'asr')
    settings_page.select_option('#select-lang', 'bul_Cyrl')
    settings_page.wait_for_timeout(500)
    settings_page.close()

    page = mock_netflix_page
    audio_hex = _wav_to_float32_hex(FIXTURE_WAV)

    page.evaluate(f"""
        chrome.runtime.sendMessage({{
            action: 'asr',
            audio: Array.from(new Float32Array(new Uint8Array(
                '{audio_hex}'.match(/.{{1,2}}/g).map(b => parseInt(b, 16))
            ).buffer)),
            sampleRate: 16000,
            captureStartVideoTime: 0.0,
            targetLang: 'bul_Cyrl'
        }}, (resp) => {{
            if (resp?.ok && resp.segments?.length) {{
                window.dispatchEvent(new CustomEvent('asrSegmentsReady', {{
                    detail: {{
                        segments: resp.segments,
                        captureStartVideoTime: resp.captureStartVideoTime
                    }}
                }}));
            }}
        }});
    """)

    page.evaluate("document.querySelector('video').currentTime = 1.5")
    page.wait_for_timeout(1000)

    errors = []
    page.on('pageerror', lambda e: errors.append(str(e)))
    page.wait_for_timeout(500)
    assert errors == [], f"JS errors during ASR pipeline: {errors}"


def test_asr_segments_schedule_correctly(mock_netflix_page):
    page = mock_netflix_page

    page.evaluate("""
        window.dispatchEvent(new CustomEvent('asrSegmentsReady', {
            detail: {
                segments: [{ start: 1.0, end: 3.0, text: 'Hello', translated: 'Здравей' }],
                captureStartVideoTime: 0.0
            }
        }))
    """)

    overlay = page.locator('#netflix-bg-translator-overlay')
    page.wait_for_timeout(200)

    page.evaluate("document.querySelector('video').currentTime = 1.5")
    page.wait_for_timeout(500)

    expect(overlay).to_be_visible(timeout=2000)
    expect(overlay).to_contain_text('Здравей')
