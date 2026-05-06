import json
import tempfile
from pathlib import Path

from live_helpers import extract_movie_id, write_json


def test_extract_movie_id_standard():
    assert extract_movie_id("https://www.netflix.com/watch/81522498") == "81522498"


def test_extract_movie_id_with_query():
    assert extract_movie_id("https://www.netflix.com/watch/81522498?foo=bar") == "81522498"


def test_extract_movie_id_with_trailing_slash():
    assert extract_movie_id("https://www.netflix.com/watch/81522498/") == "81522498"


def test_write_json_creates_file():
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        meta = {"movie_id": "81522498", "movie_url": "https://www.netflix.com/watch/81522498",
                "run_at": "2026-05-06T19:30:00", "target_language": "bul_Cyrl",
                "subtitle_count_requested": 5}
        pairs = [{"n": 1, "original": "Hello", "translated": "Здравей",
                  "start_time_ms": 1000, "end_time_ms": 2000, "collected_at": "2026-05-06T19:30:05"}]
        write_json(out, pairs, meta)
        data = json.loads((out / "subtitles.json").read_text())
        assert data["movie_id"] == "81522498"
        assert data["pairs"][0]["original"] == "Hello"
        assert data["subtitle_count_requested"] == 5


def test_write_json_overwrites_on_second_call():
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        meta = {"movie_id": "1", "movie_url": "u", "run_at": "t",
                "target_language": "bul_Cyrl", "subtitle_count_requested": 2}
        write_json(out, [{"n": 1, "original": "A", "translated": "B",
                          "start_time_ms": 0, "end_time_ms": 1, "collected_at": "t"}], meta)
        write_json(out, [{"n": 1, "original": "A", "translated": "B",
                          "start_time_ms": 0, "end_time_ms": 1, "collected_at": "t"},
                         {"n": 2, "original": "C", "translated": "D",
                          "start_time_ms": 2, "end_time_ms": 3, "collected_at": "t"}], meta)
        data = json.loads((out / "subtitles.json").read_text())
        assert len(data["pairs"]) == 2


from live_helpers import generate_html_report


def test_generate_html_report_creates_file():
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        meta = {"movie_id": "81522498", "movie_url": "https://www.netflix.com/watch/81522498",
                "run_at": "2026-05-06T19:30:00", "target_language": "bul_Cyrl",
                "subtitle_count_requested": 5}
        pairs = [
            {"n": 1, "original": "Hello world", "translated": "Здравей свят",
             "start_time_ms": 1000, "end_time_ms": 3000, "collected_at": "2026-05-06T19:30:05"},
            {"n": 2, "original": "Goodbye", "translated": None,
             "start_time_ms": 4000, "end_time_ms": 5000, "collected_at": "2026-05-06T19:30:35"},
        ]
        generate_html_report(out, pairs, meta)
        html = (out / "report.html").read_text()
        assert "81522498" in html
        assert "Hello world" in html
        assert "Здравей свят" in html
        assert "Goodbye" in html
        assert "%" in html
