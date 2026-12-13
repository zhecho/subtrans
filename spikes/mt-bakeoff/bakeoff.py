"""THROWAWAY SPIKE: compare EN->BG subtitle translation quality.

  nllb      : NLLB-200-distilled-1.3B, one line at a time (what the project does today)
  tg_line   : TranslateGemma-4B (llama-server), one line at a time
  tg_ctx    : TranslateGemma-4B, each line translated with the surrounding lines as context

Usage:
  python bakeoff.py nllb    <srt> <out.json> [n]   # run with server/.venv python
  python bakeoff.py gemma   <srt> <out.json> [n]   # needs llama-server on :8811
  python bakeoff.py report  <nllb.json> <gemma.json> <out.md>
"""
import json
import os
import re
import sys
import time
import urllib.request


def parse_srt(path, n):
    blocks = re.split(r"\n\s*\n", open(path, encoding="utf-8-sig").read().strip())
    cues = []
    for b in blocks:
        lines = b.strip().splitlines()
        if len(lines) >= 3 and "-->" in lines[1]:
            cues.append(" ".join(l.strip() for l in lines[2:]))
    return cues[:n]


def run_nllb(cues):
    import torch
    from transformers import AutoModelForSeq2SeqLM, AutoTokenizer

    dev = "mps" if torch.backends.mps.is_available() else "cpu"
    mid = "facebook/nllb-200-distilled-1.3B"
    tok = AutoTokenizer.from_pretrained(mid, src_lang="eng_Latn")
    model = AutoModelForSeq2SeqLM.from_pretrained(mid, dtype=torch.float16).to(dev).eval()
    out, t0 = [], time.time()
    for c in cues:
        inp = tok(c, return_tensors="pt").to(dev)
        with torch.no_grad():
            g = model.generate(**inp, forced_bos_token_id=tok.convert_tokens_to_ids("bul_Cyrl"),
                               max_new_tokens=200, do_sample=False)
        out.append(tok.batch_decode(g, skip_special_tokens=True)[0])
    return out, (time.time() - t0) / len(cues)


PROMPT = (
    "You are a professional English (en) to Bulgarian (bg) translator. Your goal is to "
    "accurately convey the meaning and nuances of the original English text while adhering "
    "to Bulgarian grammar, vocabulary, and cultural sensitivities.\n"
    "Produce only the Bulgarian translation, without any additional explanations or commentary. "
    "Please translate the following English text into Bulgarian:\n\n\n{text}"
)


def gemma(text):
    body = json.dumps({
        "messages": [{"role": "user", "content": PROMPT.format(text=text)}],
        "temperature": 0, "max_tokens": 400,
    }).encode()
    req = urllib.request.Request(os.environ.get("GEMMA_URL", "http://127.0.0.1:8811") + "/v1/chat/completions", body,
                                 {"Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(req, timeout=300))["choices"][0]["message"]["content"].strip()


def run_gemma(cues, window=3):
    t0 = time.time()
    line = [gemma(c) for c in cues]
    t_line = (time.time() - t0) / len(cues)

    # Context mode: translate a numbered dialogue window, keep only the target line.
    ctx, t0 = [], time.time()
    for i, c in enumerate(cues):
        lo, hi = max(0, i - window), min(len(cues), i + window + 1)
        numbered = "\n".join(f"[{j - lo + 1}] {cues[j]}" for j in range(lo, hi))
        res = gemma(numbered)
        want = i - lo + 1
        m = re.search(rf"^\s*\[{want}\]\s*(.+)$", res, re.M)
        ctx.append(m.group(1).strip() if m else f"(parse failed) {res}")
    t_ctx = (time.time() - t0) / len(cues)
    return line, ctx, t_line, t_ctx


def main():
    mode = sys.argv[1]
    if mode == "report":
        nl, gm, out = (json.load(open(sys.argv[2])), json.load(open(sys.argv[3])), sys.argv[4])
        rows = ["| # | English | NLLB-1.3B (per line) | TranslateGemma-4B (per line) | TranslateGemma-4B (with context) |",
                "|---|---|---|---|---|"]
        for i, en in enumerate(nl["en"]):
            cells = [en, nl["nllb"][i], gm["tg_line"][i], gm["tg_ctx"][i]]
            rows.append(f"| {i + 1} | " + " | ".join(x.replace("|", "/").replace("\n", " ") for x in cells) + " |")
        head = (f"# EN→BG subtitle bake-off (Tears of Steel, first {len(nl['en'])} cues)\n\n"
                f"Avg seconds/line: NLLB {nl['sec']:.2f} · TG per-line {gm['sec_line']:.2f} · TG context {gm['sec_ctx']:.2f}\n\n")
        open(out, "w").write(head + "\n".join(rows) + "\n")
        print(f"wrote {out}")
        return

    srt, out = sys.argv[2], sys.argv[3]
    n = int(sys.argv[4]) if len(sys.argv) > 4 else 40
    cues = parse_srt(srt, n)
    if mode == "nllb":
        tr, sec = run_nllb(cues)
        json.dump({"en": cues, "nllb": tr, "sec": sec}, open(out, "w"), ensure_ascii=False, indent=1)
    elif mode == "gemma":
        line, ctx, sl, sc = run_gemma(cues)
        json.dump({"en": cues, "tg_line": line, "tg_ctx": ctx, "sec_line": sl, "sec_ctx": sc},
                  open(out, "w"), ensure_ascii=False, indent=1)
    print(f"{mode}: done -> {out}")


if __name__ == "__main__":
    main()
