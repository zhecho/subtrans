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


# Persistent profile so system Chrome remembers the extension across runs.
# First run creates the profile; subsequent runs reuse it (extension stays loaded).
_CHROME_PROFILE = Path.home() / ".netflix-test-chrome"


def _prepare_profile(profile_dir: Path) -> None:
    """Pre-write Preferences to enable developer mode so --load-extension is accepted."""
    default_dir = profile_dir / "Default"
    default_dir.mkdir(parents=True, exist_ok=True)
    prefs_file = default_dir / "Preferences"
    try:
        prefs = json.loads(prefs_file.read_text()) if prefs_file.exists() else {}
    except Exception:
        prefs = {}
    prefs.setdefault("extensions", {}).setdefault("ui", {})["developer_mode"] = True
    prefs_file.write_text(json.dumps(prefs))


@pytest.fixture(scope="session")
def browser_context():
    profile_dir = Path(os.getenv("CHROME_PROFILE", str(_CHROME_PROFILE)))
    _prepare_profile(profile_dir)
    with sync_playwright() as p:
        headless = os.getenv("HEADLESS", "false").lower() == "true"
        # channel='chrome' uses system Chrome which has Widevine DRM for Netflix.
        # Persistent profile dir means the extension survives across runs.
        ctx = p.chromium.launch_persistent_context(
            str(profile_dir),
            headless=headless,
            slow_mo=300,
            channel="chrome",
            args=[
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
    # Strategy 1: service worker already registered (fastest path on repeat runs)
    for w in browser_context.service_workers:
        if w.url.startswith("chrome-extension://"):
            return w.url.split("/")[2]

    # Strategy 2: wait for service worker event while navigating (triggers extension init)
    try:
        with browser_context.expect_event("serviceworker", timeout=12000) as sw_info:
            pg = browser_context.new_page()
            pg.goto("about:blank")
            pg.wait_for_timeout(1000)
            pg.close()
        worker = sw_info.value
        if worker.url.startswith("chrome-extension://"):
            return worker.url.split("/")[2]
    except Exception:
        pass

    # Strategy 3: shadow DOM selector on chrome://extensions/ (works with Playwright Chromium)
    pg = browser_context.new_page()
    pg.goto("chrome://extensions/")
    pg.wait_for_timeout(2000)
    ext_id = pg.evaluate("""() => {
        const walk = (root) => {
            for (const el of root.querySelectorAll('[id]')) {
                const id = el.getAttribute('id');
                if (id && /^[a-z]{32}$/.test(id)) return id;
            }
            for (const el of root.querySelectorAll('*')) {
                if (el.shadowRoot) {
                    const found = walk(el.shadowRoot);
                    if (found) return found;
                }
            }
            return null;
        };
        return walk(document);
    }""")
    pg.close()
    return ext_id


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


@pytest.fixture
def live_netflix_page(browser_context, extension_id):
    """
    Full live Netflix fixture: login, enable English subtitles, inject JS bridge + overlay.
    Yields (page, output_dir, pairs, meta, subtitle_count, browser_timeout).
    Generates HTML report in finally block.
    """
    from live_helpers import (
        extract_movie_id, write_json, generate_html_report,
        inject_overlay, netflix_login, enable_english_subtitles,
    )

    missing = [v for v in ["NETFLIX_USR", "NETFLIX_PASS", "NETFLIX_PROFILE_NAME", "TEST_MOVIE_URL"]
               if not os.getenv(v)]
    if missing:
        pytest.skip(f"Missing required env vars: {', '.join(missing)}")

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
    page = browser_context.new_page()

    if extension_id is None:
        pytest.fail("Extension not loaded — check manifest.json is valid")

    try:
        page.goto(f"chrome-extension://{extension_id}/popup/settings.html",
                  wait_until="domcontentloaded")
        page.evaluate("() => chrome.storage.sync.set({ mode: 'subtitles', enabled: true, targetLang: 'bul_Cyrl' })")
        page.wait_for_timeout(300)

        netflix_login(page, usr, password, pin, profile_name)

        page.goto(movie_url, wait_until="domcontentloaded")
        page.wait_for_selector("video", timeout=30000)
        page.wait_for_timeout(2000)

        enable_english_subtitles(page)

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
