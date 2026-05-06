"""
Live Netflix e2e subtitle comparison test.

Requires .env at repo root with:
  NETFLIX_USR, NETFLIX_PASS, NETFLIX_PROFILE_NAME, TEST_MOVIE_URL
Optional:
  NETFLIX_USR_PIN, SUBTITLE_COUNT (default 5), BROWSER_TIMEOUT (default 30), HEADLESS

Run:
  pytest tests/test_live_netflix.py -v -s
"""
import time

import pytest

from live_helpers import update_overlay, write_json


def test_live_subtitle_comparison(live_netflix_page):
    """
    Collect SUBTITLE_COUNT subtitle/translation pairs from the live Netflix player.
    Saves results to results/<movie_id>/<timestamp>/ regardless of pass/fail.
    """
    page, output_dir, pairs, meta, subtitle_count, browser_timeout = live_netflix_page

    total_timeout = subtitle_count * browser_timeout
    start = time.time()
    last_js_count = 0

    while len(pairs) < subtitle_count:
        if time.time() - start > total_timeout:
            pytest.fail(
                f"Timed out after {total_timeout}s — "
                f"collected only {len(pairs)}/{subtitle_count} pairs. "
                f"Results saved to {output_dir}"
            )

        page.wait_for_timeout(500)

        js_pairs = page.evaluate("window.__nfxtPairs || []")
        new_pairs = js_pairs[last_js_count:]
        last_js_count = len(js_pairs)

        for raw in new_pairs:
            n = len(pairs) + 1
            pair = {**raw, "n": n}
            pairs.append(pair)
            write_json(output_dir, pairs, meta)
            update_overlay(page, pair, n, subtitle_count)

            trans = pair["translated"] or "(timeout)"
            print(f"\n[{n}/{subtitle_count}] EN: {pair['original']}")
            print(f"           TR: {trans}")

    page.evaluate("document.querySelector('video')?.pause()")
    print(f"\nDone. Results saved to: {output_dir}")
