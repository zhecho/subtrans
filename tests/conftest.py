import os
import subprocess
import tempfile
import time

import pytest
import requests
from playwright.sync_api import sync_playwright

EXTENSION_PATH = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
SERVER_DIR = os.path.join(EXTENSION_PATH, "server")


@pytest.fixture(scope="session")
def browser_context():
    with sync_playwright() as p:
        tmpdir = tempfile.mkdtemp()
        ctx = p.chromium.launch_persistent_context(
            tmpdir,
            headless=False,
            slow_mo=300,
            args=[
                f"--disable-extensions-except={EXTENSION_PATH}",
                f"--load-extension={EXTENSION_PATH}",
                "--autoplay-policy=no-user-gesture-required",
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
    return ext_id


@pytest.fixture
def mock_netflix_page(page, extension_id):
    """Navigate to a mocked Netflix watch page so content scripts inject."""
    mock_path = os.path.join(EXTENSION_PATH, "tests", "test_fixtures", "mock_netflix.html")
    with open(mock_path) as f:
        html_content = f.read()
    page.route("https://www.netflix.com/watch/test", lambda route: route.fulfill(
        status=200,
        content_type="text/html",
        body=html_content,
    ))
    page.goto("https://www.netflix.com/watch/test")
    page.wait_for_timeout(1500)
    return page


@pytest.fixture(scope="session")
def native_server():
    """Start the native server subprocess, yield, then stop."""
    venv_python = os.path.join(SERVER_DIR, ".venv", "bin", "python3")
    proc = subprocess.Popen(
        [venv_python, "server.py"],
        cwd=SERVER_DIR,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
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
