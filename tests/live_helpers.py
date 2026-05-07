import json
import re
from pathlib import Path

from jinja2 import Environment, FileSystemLoader

_TEMPLATES_DIR = Path(__file__).parent / "templates"


def extract_movie_id(url: str) -> str:
    match = re.search(r"/watch/(\d+)", url)
    if not match:
        raise ValueError(f"Cannot extract movie ID from URL: {url}")
    return match.group(1)


def write_json(output_dir: Path, pairs: list, meta: dict) -> None:
    data = {**meta, "pairs": pairs}
    (output_dir / "subtitles.json").write_text(
        json.dumps(data, ensure_ascii=False, indent=2)
    )


def generate_html_report(output_dir: Path, pairs: list, meta: dict) -> None:
    env = Environment(loader=FileSystemLoader(str(_TEMPLATES_DIR)), autoescape=True)
    template = env.get_template("report.html.jinja")
    ok_count = sum(1 for p in pairs if p.get("translated"))
    success_rate = round(ok_count / len(pairs) * 100) if pairs else 0
    html = template.render(meta=meta, pairs=pairs, success_rate=success_rate)
    (output_dir / "report.html").write_text(html, encoding="utf-8")


def inject_overlay(page, total: int) -> None:
    """Inject fixed comparison div at top of viewport using DOM methods."""
    page.evaluate(
        """(total) => {
        const existing = document.getElementById('nfxt-overlay');
        if (existing) existing.remove();

        const el = document.createElement('div');
        el.id = 'nfxt-overlay';
        el.style.cssText = 'position:fixed;top:0;left:0;right:0;z-index:999999;' +
            'background:rgba(0,0,0,0.88);color:#fff;font-family:monospace;font-size:14px;' +
            'display:grid;grid-template-columns:1fr 1fr;border-bottom:2px solid #e50914;' +
            'pointer-events:none;';

        const left = document.createElement('div');
        left.style.cssText = 'padding:8px 12px;border-right:1px solid #333;';
        const leftLabel = document.createElement('div');
        leftLabel.style.cssText = 'font-size:10px;color:#888;margin-bottom:4px;';
        leftLabel.textContent = 'NETFLIX (EN)';
        const leftText = document.createElement('div');
        leftText.id = 'nfxt-original';
        leftText.style.minHeight = '20px';
        leftText.textContent = '—';
        left.appendChild(leftLabel);
        left.appendChild(leftText);

        const right = document.createElement('div');
        right.style.padding = '8px 12px';
        const rightLabel = document.createElement('div');
        rightLabel.style.cssText = 'font-size:10px;color:#888;margin-bottom:4px;';
        rightLabel.textContent = 'PLUGIN TRANSLATION';
        const rightText = document.createElement('div');
        rightText.id = 'nfxt-translated';
        rightText.style.minHeight = '20px';
        rightText.textContent = '—';
        right.appendChild(rightLabel);
        right.appendChild(rightText);

        const progress = document.createElement('div');
        progress.id = 'nfxt-progress';
        progress.style.cssText = 'grid-column:1/-1;text-align:center;padding:4px;' +
            'font-size:11px;color:#555;border-top:1px solid #222;';
        progress.textContent = '0 / ' + total;

        el.appendChild(left);
        el.appendChild(right);
        el.appendChild(progress);
        document.body.appendChild(el);
    }""",
        total,
    )


def update_overlay(page, pair: dict, n: int, total: int) -> None:
    """Update comparison overlay text content after each pair."""
    original = pair.get("original", "")
    translated = pair.get("translated") or "(timeout)"
    page.evaluate(
        """([original, translated, n, total]) => {
        const o = document.getElementById('nfxt-original');
        const t = document.getElementById('nfxt-translated');
        const p = document.getElementById('nfxt-progress');
        if (o) o.textContent = original;
        if (t) t.textContent = translated;
        if (p) p.textContent = n + ' / ' + total;
    }""",
        [original, translated, n, total],
    )


def netflix_login(page, usr: str, password: str, pin: str, profile_name: str) -> None:
    """
    Log into Netflix and select the named profile.

    Actual flow:
      1. Fill email → submit
      2. Netflix shows verification code page — user enters code manually in browser
      3. Profile selection page loads — click profile_name
      4. PIN prompt appears — enter pin digits
      5. Arrive at /browse
    """
    page.goto("https://www.netflix.com/login", wait_until="domcontentloaded")

    # Dismiss cookie/consent banner if present (common in EU)
    for sel in [
        "button[data-uia='accept-cookies-button']",
        "button:has-text('Accept All')",
        "button:has-text('Accept')",
    ]:
        try:
            page.click(sel, timeout=2000)
            page.wait_for_timeout(500)
            break
        except Exception:
            continue

    # Step 1: fill email and submit
    try:
        page.fill("input[name='userLoginId']", usr, timeout=15000)
    except Exception:
        raise RuntimeError("Netflix email input not found — login page selector may have changed")

    # Netflix uses different button labels — try each in order
    for btn_sel in [
        "button[data-uia='login-submit-button']",
        "button:has-text('Continue')",
        "button:has-text('Next')",
        "button[type='submit']",
    ]:
        try:
            page.click(btn_sel, timeout=5000)
            break
        except Exception:
            continue

    # Step 2: Netflix sends a verification code to email.
    # Wait for the page to leave /login (user enters the code manually in the browser).
    print(
        "\n[LOGIN] Check your email and enter the verification code in the browser. "
        "Waiting up to 90 seconds...",
        flush=True,
    )
    try:
        page.wait_for_function(
            "() => !window.location.href.includes('/login')",
            timeout=90000,
        )
    except Exception:
        raise RuntimeError(
            "Still on /login after 90s — enter the verification code in the browser."
        )

    # Step 3: Profile selection page — click the named profile
    print(f"[LOGIN] On profile page — clicking profile '{profile_name}'...", flush=True)
    try:
        page.click(f"[data-uia='profile-name']:has-text('{profile_name}')", timeout=20000)
    except Exception:
        raise RuntimeError(
            f"Could not find profile '{profile_name}' — "
            "check NETFLIX_PROFILE_NAME matches exactly (case-sensitive)"
        )

    # Step 4: Enter PIN if the profile is locked
    try:
        page.wait_for_selector("[data-uia='pin-number-input']", timeout=6000)
        print(f"[LOGIN] PIN required — entering {len(pin)}-digit PIN...", flush=True)
        for digit in pin:
            page.type("[data-uia='pin-number-input']", digit)
            page.wait_for_timeout(200)
    except Exception:
        pass  # No PIN on this profile

    # Step 5: Wait to reach /browse
    try:
        page.wait_for_url("**/browse**", timeout=30000)
    except Exception:
        raise RuntimeError(
            "Never reached /browse after profile selection. "
            "Check PIN or complete any remaining prompts in the browser."
        )
    print("[LOGIN] Logged in successfully.", flush=True)


def enable_english_subtitles(page) -> None:
    """Open Netflix player subtitle menu and select the English subtitle track."""
    page.mouse.move(640, 400)
    page.wait_for_timeout(1200)
    page.mouse.move(640, 400)

    subtitle_btn_selectors = [
        "[data-uia='control-button-mediaplayer-subtitle']",
        "[data-uia='player-controls-audio-subtitle']",
        "button.player-button-subtitle",
        "[aria-label*='ubtitle' i]",
    ]
    clicked = False
    for sel in subtitle_btn_selectors:
        try:
            page.click(sel, timeout=3000)
            clicked = True
            break
        except Exception:
            continue
    if not clicked:
        raise RuntimeError(
            "Could not open Netflix subtitle menu. "
            "Update subtitle_btn_selectors in live_helpers.enable_english_subtitles()"
        )

    page.wait_for_timeout(800)

    selected = False
    subtitle_item_selectors = [
        "[data-uia='audio-subtitle-controller-subtitle-item-english']",
        "span.subtitle-menu-item",
        "[role='menuitem']",
        "li",
    ]
    for sel in subtitle_item_selectors:
        try:
            for item in page.locator(sel).all():
                text = item.inner_text()
                if "English" in text and "[CC]" not in text:
                    item.click()
                    selected = True
                    break
            if selected:
                break
        except Exception:
            continue

    if not selected:
        try:
            page.locator("text=English").first.click(timeout=3000)
            selected = True
        except Exception:
            pass

    if not selected:
        raise RuntimeError(
            "Could not select English subtitle track. "
            "Update subtitle_item_selectors in live_helpers.enable_english_subtitles()"
        )

    page.wait_for_timeout(500)
