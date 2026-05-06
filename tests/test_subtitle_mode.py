from playwright.sync_api import expect


def test_overlay_renders_translated_subtitle(mock_netflix_page):
    page = mock_netflix_page
    page.wait_for_timeout(1000)

    page.evaluate("""
        window.dispatchEvent(new CustomEvent('displayBulgarianSubtitle', {
            detail: {
                translation: 'Здравей свят',
                originalText: 'Hello world',
                startTime: 0,
                endTime: 3000,
                timestamp: Date.now()
            }
        }))
    """)

    overlay = page.locator('#netflix-bg-translator-overlay')
    expect(overlay).to_be_visible(timeout=3000)
    expect(overlay).to_contain_text('Здравей')


def test_overlay_hides_after_duration(mock_netflix_page):
    page = mock_netflix_page
    page.evaluate("""
        window.dispatchEvent(new CustomEvent('displayBulgarianSubtitle', {
            detail: { translation: 'Тест', originalText: 'Test', startTime: 0, endTime: 1200, timestamp: Date.now() }
        }))
    """)
    overlay = page.locator('#netflix-bg-translator-overlay')
    expect(overlay).to_be_visible(timeout=2000)
    page.wait_for_timeout(2500)
    expect(overlay).to_be_hidden(timeout=2000)


def test_overlay_shows_same_text_twice(mock_netflix_page):
    """Overlay correctly displays successive subtitles (smoke test for re-display)."""
    page = mock_netflix_page
    for text in ['Първи ред', 'Втори ред']:
        page.evaluate(f"""
            window.dispatchEvent(new CustomEvent('displayBulgarianSubtitle', {{
                detail: {{ translation: '{text}', originalText: 'test', startTime: 0, endTime: 2000, timestamp: Date.now() }}
            }}))
        """)
        overlay = page.locator('#netflix-bg-translator-overlay')
        expect(overlay).to_be_visible(timeout=2000)
        expect(overlay).to_contain_text(text)
        page.wait_for_timeout(200)
