# Subtrans

Translated Netflix subtitles on macOS, shown over the video. When a title has subtitles in your
language, Netflix's own track is shown as-is. Otherwise its English (or original-language) track is
translated on your Mac by TranslateGemma, ahead of the playhead, and cached.

Two parts:

- **`Subtrans.app`** (`app/`): a menu-bar app written in Rust. It draws a click-through subtitle bar
  that stays on top, also over fullscreen Chrome, on the display that shows Chrome's window. It runs
  the translation model with llama.cpp on Metal. Nothing leaves the Mac.
- **The helper** (`helper/`): a small Chrome extension. It reads which subtitle tracks the Netflix
  player was given, downloads the chosen one, and reports the playback clock. It sends both to the
  app over `ws://127.0.0.1:47321`. It never touches the video, the audio, the DRM, or Netflix's
  requests. While the app is connected, it hides Netflix's own subtitle rendering.

Requirements:

- macOS 14.2 or later, on Apple Silicon
- Google Chrome 116 or later
- About 3 GB free disk for the 4B model (about 10 GB if you also try 12B)

## 1. Install the build tools (once)

```bash
xcode-select --install          # Command Line Tools (compiler, Metal); skip if Xcode is installed
brew install rustup cmake       # Rust installer and cmake (llama.cpp is built with cmake)
```

Homebrew's `rustup` is keg-only, so put it and Cargo's bin folder on your PATH. Add this line to
`~/.zshrc`, then open a new terminal:

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
```

Then:

```bash
rustup default stable           # Rust 1.85 or later (the crate uses edition 2024)
cargo install cargo-bundle      # makes the .app bundle
```

## 2. Build and install the app

```bash
git clone git@gitlab.partizani.eu:zgc/netflix-plg-asr-mt-translator.git
cd netflix-plg-asr-mt-translator/app
cargo bundle --release --bin subtrans --format osx
```

The first build compiles llama.cpp and takes several minutes. The bundle is written to
`target/release/bundle/osx/Subtrans.app` at the repository root.

Install and start it:

```bash
cp -R ../target/release/bundle/osx/Subtrans.app /Applications/
open /Applications/Subtrans.app
```

Subtrans has no Dock icon and no window. Look for **Sub** in the menu bar at the top right of the
screen.

To start it at login: **System Settings → General → Login Items & Extensions**, click **+** under
"Open at Login" and choose `/Applications/Subtrans.app`.

### First start: the model

The app needs the TranslateGemma model file:

| Menu choice | File | Size |
|---|---|---|
| TranslateGemma 4B (default) | `translategemma-4b-it-Q4_K_M.gguf` | ≈ 2.5 GB |
| TranslateGemma 12B | `translategemma-12b-it-Q4_K_M.gguf` | ≈ 7.3 GB |

If the file is already in your Hugging Face cache, the app links it from there (`$HF_HUB_CACHE`,
else `$HF_HOME/hub`, else `~/.cache/huggingface/hub`). Otherwise it downloads it from Hugging Face.
Either way the file is checked against a pinned sha256.

The download starts as soon as the app starts. Once you play a title that needs translating, the
overlay shows "Downloading model… N%" and the menu says "Status: Downloading model…".

## 3. Install the helper in Chrome

1. Open Chrome and go to `chrome://extensions`.
2. Turn on **Developer mode** (switch at the top right).
3. Click **Load unpacked** and choose the `helper` folder inside your clone, for example
   `~/…/netflix-plg-asr-mt-translator/helper`. Choose the folder itself, the one that holds
   `manifest.json`.
4. Check that it appears as **Subtrans helper 0.1.0** with ID `iieikaiajnclkfifliffhodopbjipcbb`.
   The ID is fixed by the `key` in `helper/manifest.json`, and the app accepts connections only
   from that extension.
5. Reload any Netflix tab that was already open, or open a new one. The helper is added only to
   pages loaded after it was installed.

Chrome loads an unpacked extension from that folder, so keep the clone where it is. After a
`git pull` that changes `helper/`, click the reload arrow on the Subtrans helper card in
`chrome://extensions`, then reload the Netflix tab.

## 4. Use it

1. Make sure **Sub** is in the menu bar (Subtrans is running).
2. Play any title on netflix.com in Chrome. Netflix's own subtitles disappear and the Subtrans bar
   shows the lines instead.
3. A new title starts with dimmed English lines, which turn into translations within a few seconds.
   Translation starts at the playhead and works ahead. Translations are cached, so rewatching or
   restarting the app does not translate again.

The **Sub** menu:

| Item | What it does |
|---|---|
| Status: … | What the app is doing, for example `Ready`, `Helper not connected`, `Translating…`, `Netflix subtitles`, `No subtitles for this title`, `Model missing` |
| Enabled | Show or hide the subtitle bar |
| Target language | 19 languages; default Bulgarian |
| Model | TranslateGemma 4B (default) or 12B; switching unloads one model before loading the other |
| Show original | Adds the source line in smaller text under the translation |
| Font size | 22, 28 (default), 34, 40 |
| Quit Subtrans | Quits after the model is released |

When the title already has subtitles in the target language, they are shown as they are and the
menu says "Status: Netflix subtitles".

Files:

| What | Where |
|---|---|
| Settings | `~/Library/Application Support/subtrans/settings.toml` |
| Models | `~/Library/Application Support/subtrans/models` (or `$SUBTRANS_DATA_DIR/models`) |
| Translation cache | `~/Library/Caches/subtrans/translations` |

To see the app's log, run it from a terminal: `/Applications/Subtrans.app/Contents/MacOS/subtrans`.
Set `RUST_LOG=debug` for more, and `SUBTRANS_LLAMA_LOG=1` for llama.cpp's own log.

### Troubleshooting

- **The menu says "Helper not connected" while Netflix plays.** Check that the helper is enabled
  in `chrome://extensions`, then reload the Netflix tab. The helper retries the connection every
  1–30 s, so it also connects on its own once the app runs.
- **The menu says "Status: Error" and the overlay "Error: Port 47321 in use".** Something else
  holds the port: another Subtrans, `helper_probe`, or the e2e test. Check with
  `lsof -nP -iTCP:47321`, quit it, and start Subtrans again.

### Uninstall

Quit Subtrans from its menu, then:

```bash
rm -rf /Applications/Subtrans.app
rm -rf ~/Library/Application\ Support/subtrans ~/Library/Caches/subtrans
```

Remove the helper with **Remove** on its card in `chrome://extensions`.

## Tests

```bash
cargo test -p subtrans                      # unit and integration tests
node --test helper/                         # helper: track selection and service-worker keepalive
cargo test -p subtrans --test helper_e2e -- --ignored --test-threads=1
```

The last command is the end-to-end test of the helper. It needs Chrome for Testing (from
Playwright's cache in `~/Library/Caches/ms-playwright`, or set `SUBTRANS_CHROME` to the browser
binary) and `ffmpeg`. It also uses port 47321, so quit the app first.

Other tools:

- `cargo run --release -p subtrans --bin mt-eval -- --model 4b` (or `12b`): speed and quality gate
  for the models, on the first 40 cues of `app/tests/fixtures/tos-en.srt`. It writes a table to
  `target/mt-eval-<id>.md`.
- `cargo run -p subtrans --example helper_probe -- bg`: stands in for the app's side of the bridge
  and prints what the helper sends from a real Netflix page.
- `cargo run -p subtrans --example overlay_demo`: shows the overlay with a fixed line.

## Layout

```
app/src/
  bin/subtrans.rs   the app: threads for bridge, dispatch, translation; AppKit on the main thread
  bin/mt-eval.rs    model speed and quality gate
  bridge.rs         WebSocket server for the helper (origin-checked, keepalive)
  subs.rs           TTML / WebVTT / SRT parsing
  clock.rs          playback clock (seek / new-title detection, stops when ticks stop)
  mt/               TranslateGemma prompt, numbered blocks with context, validation, llama.cpp
  scheduler.rs      playhead-first translation worker
  worker_slot.rs    one live model at a time across model switches and Quit
  cache.rs          on-disk translation cache
  models.rs         model download and verification
  app_state.rs      helper events → state → overlay frame
  overlay/          AppKit panel (click-through, all Spaces, over fullscreen, follows Chrome's display)
  tray.rs           menu-bar menu
  settings.rs
app/macos/          Info.plist additions (LSUIElement: no Dock icon)
app/examples/       helper_probe, overlay_demo
helper/             Chrome extension (manifest V3)
spikes/             throwaway experiments behind the design (audio tap, MT bake-off, panel)
docs/superpowers/   design specs and implementation plans
```

Planned next: an audio path for titles without any subtitle track (system-audio tap → VAD → ASR →
the same translation path). It has its own design in `docs/superpowers/specs/`.
