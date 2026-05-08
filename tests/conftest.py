import json
import os
import subprocess
import tempfile
import time
from datetime import datetime
from pathlib import Path

import pytest
import requests
from dotenv import load_dotenv
from playwright.sync_api import sync_playwright

load_dotenv(Path(__file__).parent.parent / ".env")

EXTENSION_PATH = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
SERVER_DIR = os.path.join(EXTENSION_PATH, "server")
RESULTS_DIR = Path(__file__).parent.parent / "results"

# Persistent Chrome profile for live Netflix tests (system Chrome + Widevine).
# One-time setup required — see live_browser_context docstring below.
_LIVE_CHROME_PROFILE = Path(
    os.getenv("CHROME_PROFILE", str(Path.home() / ".netflix-test-chrome"))
)


# ---------------------------------------------------------------------------
# Standard fixtures — use Playwright's Chromium (works for all non-live tests)
# ---------------------------------------------------------------------------

@pytest.fixture(scope="session")
def browser_context():
    with sync_playwright() as p:
        tmpdir = tempfile.mkdtemp()
        headless = os.getenv("HEADLESS", "false").lower() == "true"
        ctx = p.chromium.launch_persistent_context(
            tmpdir,
            headless=headless,
            slow_mo=300,
            args=[
                f"--disable-extensions-except={EXTENSION_PATH}",
                f"--load-extension={EXTENSION_PATH}",
                "--autoplay-policy=no-user-gesture-required",
                "--disable-blink-features=AutomationControlled",
                "--no-first-run",
                "--no-default-browser-check",
            ],
        )
        yield ctx
        ctx.close()


@pytest.fixture
def page(browser_context):
    p = browser_context.new_page()
    yield p
    p.close()


@pytest.fixture(scope="session")
def extension_id(browser_context):
    p = browser_context.new_page()
    p.goto("chrome://extensions/")
    p.wait_for_timeout(1000)
    ext_id = p.evaluate("""
        () => {
            const mgr = document.querySelector('extensions-manager');
            if (!mgr) return null;
            const list = mgr.shadowRoot.querySelector('extensions-item-list');
            if (!list) return null;
            const item = list.shadowRoot.querySelector('extensions-item');
            return item ? item.getAttribute('id') : null;
        }
    """)
    p.close()
    if ext_id:
        return ext_id
    for w in browser_context.service_workers:
        if w.url.startswith("chrome-extension://"):
            return w.url.split("/")[2]
    return None


@pytest.fixture
def mock_netflix_page(page, extension_id):
    mock_path = os.path.join(EXTENSION_PATH, "tests", "test_fixtures", "mock_netflix.html")
    with open(mock_path) as f:
        html_content = f.read()
    page.route("https://www.netflix.com/watch/test", lambda route: route.fulfill(
        status=200, content_type="text/html", body=html_content,
    ))
    page.goto("https://www.netflix.com/watch/test")
    page.wait_for_timeout(1500)
    return page


@pytest.fixture(scope="session")
def native_server():
    venv_python = os.path.join(SERVER_DIR, ".venv", "bin", "python3")
    proc = subprocess.Popen(
        [venv_python, "server.py"], cwd=SERVER_DIR,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    for _ in range(30):
        try:
            r = requests.get("http://127.0.0.1:8765/health", timeout=2)
            if r.status_code == 200 and r.json().get("whisper"):
                break
        except Exception:
            pass
        time.sleep(2)
    yield proc
    proc.terminate()
    proc.wait()


# ---------------------------------------------------------------------------
# Live Netflix fixtures — system Chrome for Widevine DRM
#
# ONE-TIME SETUP (run once before first test):
#   1. open -a "Google Chrome" --args --user-data-dir=$HOME/.netflix-test-chrome
#   2. Go to chrome://extensions/ → enable Developer mode → Load unpacked
#   3. Select: /Users/zen0/prj/netflix-plg-asr-mt-translator
#   4. Close Chrome — extension is now stored in the persistent profile
# ---------------------------------------------------------------------------

@pytest.fixture(scope="session")
def live_browser_context():
    """System Chrome with persistent profile — has Widevine and the extension pre-installed."""
    _LIVE_CHROME_PROFILE.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as p:
        headless = os.getenv("HEADLESS", "false").lower() == "true"
        ctx = p.chromium.launch_persistent_context(
            str(_LIVE_CHROME_PROFILE),
            headless=headless,
            slow_mo=300,
            channel="chrome",
            args=[
                "--autoplay-policy=no-user-gesture-required",
                "--disable-blink-features=AutomationControlled",
                "--no-first-run",
                "--no-default-browser-check",
            ],
        )
        yield ctx
        ctx.close()


@pytest.fixture(scope="session")
def live_extension_id(live_browser_context):
    """Find extension ID in the persistent system Chrome profile."""
    # Service worker is the most reliable signal
    for w in live_browser_context.service_workers:
        if w.url.startswith("chrome-extension://"):
            return w.url.split("/")[2]

    try:
        with live_browser_context.expect_event("serviceworker", timeout=15000) as sw_info:
            pg = live_browser_context.new_page()
            pg.goto("about:blank")
            pg.wait_for_timeout(2000)
            pg.close()
        worker = sw_info.value
        if worker.url.startswith("chrome-extension://"):
            return worker.url.split("/")[2]
    except Exception:
        pass

    # Fallback: shadow DOM walk on chrome://extensions/
    pg = live_browser_context.new_page()
    pg.goto("chrome://extensions/")
    pg.wait_for_timeout(3000)
    ext_id = pg.evaluate("""() => {
        const walk = (root) => {
            for (const el of root.querySelectorAll('[id]')) {
                const id = el.getAttribute('id');
                if (id && /^[a-z]{32}$/.test(id)) return id;
            }
            for (const el of root.querySelectorAll('*')) {
                if (el.shadowRoot) { const r = walk(el.shadowRoot); if (r) return r; }
            }
            return null;
        };
        return walk(document);
    }""")
    pg.close()
    return ext_id


@pytest.fixture
def live_netflix_page(live_browser_context, live_extension_id):
    """
    Full live Netflix fixture using system Chrome (Widevine DRM).
    Yields (page, output_dir, pairs, meta, subtitle_count, browser_timeout).
    """
    from live_helpers import (
        extract_movie_id, write_json, generate_html_report,
        inject_overlay, netflix_login,
    )

    missing = [v for v in ["NETFLIX_USR", "NETFLIX_PASS", "NETFLIX_PROFILE_NAME", "TEST_MOVIE_URL"]
               if not os.getenv(v)]
    if missing:
        pytest.skip(f"Missing required env vars: {', '.join(missing)}")

    if live_extension_id is None:
        pytest.fail(
            "Extension not found in system Chrome profile.\n"
            "One-time setup:\n"
            "  1. open -a 'Google Chrome' --args --user-data-dir=$HOME/.netflix-test-chrome\n"
            "  2. chrome://extensions/ → Developer mode ON → Load unpacked\n"
            f"  3. Select: {EXTENSION_PATH}\n"
            "  4. Close Chrome and re-run the test."
        )

    usr = os.environ["NETFLIX_USR"]
    password = os.environ["NETFLIX_PASS"]
    pin = os.getenv("NETFLIX_USR_PIN", "")
    profile_name = os.environ["NETFLIX_PROFILE_NAME"]
    movie_url = os.environ["TEST_MOVIE_URL"]
    subtitle_count = int(os.getenv("SUBTITLE_COUNT", "5"))
    browser_timeout = int(os.getenv("BROWSER_TIMEOUT", "30"))

    movie_id = extract_movie_id(movie_url)
    run_at = datetime.now().strftime("%Y-%m-%d_%H-%M-%S")
    output_dir = RESULTS_DIR / movie_id / run_at
    output_dir.mkdir(parents=True, exist_ok=True)

    meta = {
        "movie_id": movie_id,
        "movie_url": movie_url,
        "run_at": datetime.now().isoformat(timespec="seconds"),
        "target_language": "bul_Cyrl",
        "subtitle_count_requested": subtitle_count,
    }
    pairs = []
    page = live_browser_context.new_page()

    try:
        page.goto(f"chrome-extension://{live_extension_id}/popup/settings.html",
                  wait_until="domcontentloaded")
        page.evaluate("() => chrome.storage.sync.set({ mode: 'subtitles', enabled: true, targetLang: 'bul_Cyrl' })")
        page.wait_for_timeout(300)

        netflix_login(page, usr, password, pin, profile_name)

        page.goto(movie_url, wait_until="domcontentloaded")
        page.wait_for_selector("video", timeout=30000)
        page.wait_for_timeout(2000)

        # Subtitle language assumed to be pre-set manually by the user.
        # enable_english_subtitles(page)

        page.evaluate("document.querySelector('video').play()")
        page.wait_for_timeout(1000)

        page.evaluate(f"""
        (() => {{
            window.__nfxtPairs = [];
            window.__nfxtPending = null;
            const timeoutMs = {browser_timeout * 1000};
            let timer = null;

            window.addEventListener('netflixSubtitleExtracted', (e) => {{
                window.__nfxtPending = {{
                    original: e.detail.text,
                    startTime: e.detail.startTime,
                    endTime: e.detail.endTime
                }};
                if (timer) clearTimeout(timer);
                timer = setTimeout(() => {{
                    if (window.__nfxtPending) {{
                        window.__nfxtPairs.push({{
                            original: window.__nfxtPending.original,
                            translated: null,
                            start_time_ms: window.__nfxtPending.startTime,
                            end_time_ms: window.__nfxtPending.endTime,
                            collected_at: new Date().toISOString()
                        }});
                        window.__nfxtPending = null;
                    }}
                }}, timeoutMs);
            }});

            window.addEventListener('displayBulgarianSubtitle', (e) => {{
                if (!window.__nfxtPending) return;
                if (timer) clearTimeout(timer);
                window.__nfxtPairs.push({{
                    original: window.__nfxtPending.original,
                    translated: e.detail.translation,
                    start_time_ms: window.__nfxtPending.startTime,
                    end_time_ms: window.__nfxtPending.endTime,
                    collected_at: new Date().toISOString()
                }});
                window.__nfxtPending = null;
            }});
        }})();
        """)

        inject_overlay(page, subtitle_count)

        yield page, output_dir, pairs, meta, subtitle_count, browser_timeout

    finally:
        generate_html_report(output_dir, pairs, meta)
        page.close()
