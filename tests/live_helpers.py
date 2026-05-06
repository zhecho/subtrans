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


def generate_html_report(output_dir: Path, pairs: list, meta: dict) -> None:
    env = Environment(loader=FileSystemLoader(str(_TEMPLATES_DIR)), autoescape=True)
    template = env.get_template("report.html.jinja")
    ok_count = sum(1 for p in pairs if p.get("translated"))
    success_rate = round(ok_count / len(pairs) * 100) if pairs else 0
    html = template.render(meta=meta, pairs=pairs, success_rate=success_rate)
    (output_dir / "report.html").write_text(html, encoding="utf-8")
