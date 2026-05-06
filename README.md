# Netflix ASR+MT Translator

Chrome MV3 extension that adds real-time translated subtitles to Netflix using Whisper ASR + NLLB-200 MT.

Two inference modes:
- **WASM (default)** — Transformers.js runs whisper-base + NLLB-600M entirely in-browser via an offscreen document. No setup needed.
- **Native (optional, Apple Silicon)** — mlx-whisper large-v3-turbo + NLLB-1.3B on MPS via a local FastAPI server at `localhost:8765`. Higher quality, lower latency.

Two subtitle modes:
- **Mode A (subtitles)** — hooks into Netflix's internal subtitle array push and translates each cue
- **Mode B (ASR)** — captures audio via AudioWorklet, chunks at 15s, transcribes with Whisper, then translates
- **Auto** — tries Mode A first; falls back to Mode B after 5s if no subtitles are detected

---

## Install the extension

1. Open Chrome → `chrome://extensions/`
2. Enable **Developer mode** (top right)
3. Click **Load unpacked** → select this repo folder
4. Navigate to any Netflix watch page — the extension activates automatically

---

## Native server (optional, Apple Silicon only)

Provides higher-quality inference: mlx-whisper large-v3-turbo + NLLB-1.3B on MPS.

```bash
cd server
./start.sh
```

On first run this creates a venv, installs deps (~2 min), and downloads models (~1.7 GB, cached after).
The server runs at `http://127.0.0.1:8765`. The extension popup badge turns green when it's detected.

### Manual setup

```bash
cd server
python3 -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
python3 server.py
```

### Health check

```bash
curl http://127.0.0.1:8765/health
# {"whisper": true, "nllb": true, "whisper_model": "large-v3-turbo", "nllb_model": "nllb-200-distilled-1.3B"}
```

---

## Running tests

Tests use Playwright with headed Chrome + the loaded extension.

### Setup (one-time)

```bash
cd /path/to/repo
python3 -m venv tests/.venv
source tests/.venv/bin/activate
pip install -r tests/requirements.txt
python3 -m playwright install chromium
```

### Test groups

**Fast tests** — no server needed, run in ~30s:

```bash
source tests/.venv/bin/activate
pytest tests/test_popup_ui.py tests/test_subtitle_mode.py tests/test_mode_switching.py -v --headed
```

**Language switch** (storage only, no server):

```bash
pytest tests/test_language_switch.py::test_switching_language_updates_storage -v --headed
```

**ASR segment scheduling** (no server):

```bash
pytest tests/test_asr_mode.py::test_asr_segments_schedule_correctly -v --headed
```

**Server tests** — requires native server running (starts automatically via fixture, ~2 min to load models):

```bash
pytest tests/test_server_detection.py tests/test_server_fallback.py -v --headed -s
```

**ASR end-to-end** (requires native server):

```bash
pytest tests/test_asr_mode.py -v --headed -s
```

**Language overlay** (requires native server):

```bash
pytest tests/test_language_switch.py::test_language_switch_affects_overlay -v --headed -s
```

**Full suite excluding server tests:**

```bash
pytest tests/ -v --headed \
  --ignore=tests/test_server_detection.py \
  --ignore=tests/test_server_fallback.py \
  --ignore=tests/test_asr_mode.py
```

**Full suite including server tests** (takes ~5–10 min, models must download on first run):

```bash
pytest tests/ -v --headed -s
```

### Test file overview

| File | What it tests | Needs server |
|---|---|---|
| `test_popup_ui.py` | popup renders, no JS errors, default language | No |
| `test_subtitle_mode.py` | overlay shows/hides, repeated subtitles | No |
| `test_mode_switching.py` | mode stored to chrome.storage | No |
| `test_language_switch.py::test_switching_language_updates_storage` | language stored | No |
| `test_asr_mode.py::test_asr_segments_schedule_correctly` | timed ASR overlay scheduling | No |
| `test_language_switch.py::test_language_switch_affects_overlay` | full translate pipeline | Yes |
| `test_server_detection.py` | badge goes green, `/health` JSON | Yes |
| `test_server_fallback.py` | badge reverts to WASM after server killed | Yes |
| `test_asr_mode.py::test_asr_mode_produces_overlay_with_native_server` | full ASR+MT pipeline | Yes |

---

## Project structure

```
├── manifest.json                    MV3 extension manifest
├── content-scripts/
│   ├── netflix-page-injector.js     Page-context Array.push hook (Mode A)
│   ├── netflix-monitor.js           Mode orchestrator (Auto/A/B)
│   ├── audio-capture.js             AudioWorklet controller + VAD (Mode B)
│   └── ui-overlay.js                Subtitle overlay, handles both modes
├── worklets/
│   └── pcm-processor.js             AudioWorkletProcessor, 15s ring-buffer chunks
├── background/
│   ├── cache.js                     LRU cache (500 entries)
│   ├── wasm-engine.js               Offscreen doc coordinator
│   ├── native-client.js             WebSocket client for localhost:8765
│   └── inference-router.js          Service worker entry, WASM/native routing
├── offscreen/
│   ├── offscreen.html               Shell for Transformers.js
│   └── offscreen.js                 whisper-base + NLLB-600M pipelines
├── popup/
│   ├── settings.html / .js / .css   Extension popup
├── server/
│   ├── asr.py                       mlx-whisper wrapper
│   ├── translator.py                NLLB-1.3B on MPS
│   ├── server.py                    FastAPI + WebSocket entrypoint
│   ├── start.sh                     One-liner venv + server startup
│   └── requirements.txt
├── assets/
│   ├── icons/
│   └── styles/overlay.css
└── tests/                           Playwright e2e tests
```

## Supported languages

Bulgarian, German, French, Spanish, Italian, Russian, Chinese (Simplified), Japanese, Korean.
NLLB supports 200 languages — add more options to `popup/settings.html` using [NLLB language codes](https://github.com/facebookresearch/flores/blob/main/flores200/README.md#languages-in-flores-200).

## Requirements

- Chrome 116+ (MV3 offscreen document support)
- For native server: macOS with Apple Silicon, Python 3.13+
