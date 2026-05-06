import json
import re
from pathlib import Path

from jinja2 import Environment, FileSystemLoader

_TEMPLATES_DIR = Path(__file__).parent / "templates"


def extract_movie_id(url: str) -> str:
    match = re.search(r'/watch/(\d+)', url)
    if not match:
        raise ValueError(f"Cannot extract movie ID from URL: {url}")
    return match.group(1)


def write_json(output_dir: Path, pairs: list, meta: dict) -> None:
    data = {**meta, "pairs": pairs}
    (output_dir / "subtitles.json").write_text(
        json.dumps(data, ensure_ascii=False, indent=2)
    )
