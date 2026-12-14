# Subtrans

Translated Netflix subtitles on macOS, shown over the video. When a title has subtitles in your
language, Netflix's own track is shown as-is; otherwise its English (or original-language) track is
translated on your Mac by TranslateGemma, ahead of the playhead, and cached.

Two parts:

- **`Subtrans.app`** (`app/`): a menu-bar app written in Rust. It draws a click-through subtitle bar
  that stays on top, also over fullscreen Chrome, and runs the translation model with llama.cpp on
  Metal. Nothing leaves the Mac.
- **The helper** (`helper/`): a small Chrome extension. It reads which subtitle tracks the Netflix
  player was given, downloads the chosen one, and reports the playback clock. It sends both to the
  app over `ws://127.0.0.1:47321`. It never touches the video, the audio, the DRM, or Netflix's
  requests. While the app is connected, it hides Netflix's own subtitle rendering.

Requirements: macOS 14.2+, Apple Silicon, Google Chrome.

## Build and run

```bash
# Rust toolchain (once)
brew install rustup && rustup default stable
cargo install cargo-bundle

# The app
cd app && cargo bundle --release --bin subtrans --format osx
open ../target/release/bundle/osx/Subtrans.app
```

The **Sub** item in the menu bar opens the settings:

- On/off
- Target language (default Bulgarian)
- Model: TranslateGemma 4B (default) or 12B
- Show the original under the translation
- Font size
- Quit

The menu's first line shows the current status. Settings live in
`~/Library/Application Support/subtrans/settings.toml`.

**First run:** the app needs the model file.

| Model | Size |
|---|---|
| TranslateGemma 4B Q4_K_M | ≈ 2.5 GB |
| TranslateGemma 12B Q4_K_M | ≈ 7 GB |

The app takes the file from your Hugging Face cache when it is there, otherwise it downloads it.
Either way the file is pinned by sha256, and the overlay shows the download progress. Models are
stored in `~/Library/Application Support/subtrans/models`, translations in
`~/Library/Caches/subtrans/translations`.

## Load the helper

1. Chrome → `chrome://extensions` → turn on **Developer mode**.
2. **Load unpacked** → choose the `helper/` folder.

It shows up as "Subtrans helper" with ID `iieikaiajnclkfifliffhodopbjipcbb`. The ID is fixed by the
`key` in `helper/manifest.json`, and the app accepts connections only from that origin.

Then play anything on Netflix.

## Tests

```bash
cargo test -p subtrans                      # unit and integration tests
node --test helper/                         # track selection in the helper
cargo test -p subtrans --test helper_e2e -- --ignored --test-threads=1
```

The last command is the end-to-end test of the helper. It needs Chrome for Testing (from Playwright's
cache, or set `SUBTRANS_CHROME`) and `ffmpeg`. It also uses port 47321, so quit the app first.

Other tools:

- `cargo run --release -p subtrans --bin mt-eval -- --model 4b` (or `12b`): speed and quality gate for
  the models. It writes a table to `target/mt-eval-<id>.md`.
- `cargo run -p subtrans --example helper_probe -- bg`: stands in for the app's side of the bridge
  and prints what the helper sends from a real Netflix page.
- `cargo run -p subtrans --example overlay_demo`: shows the overlay with a fixed line.

## Layout

```
app/src/
  bridge.rs     WebSocket server for the helper (origin-checked)
  subs.rs       TTML / WebVTT / SRT parsing
  clock.rs      playback clock (seek / new-title detection)
  mt/           TranslateGemma prompt, numbered blocks with context, validation, llama.cpp
  scheduler.rs  playhead-first translation worker
  cache.rs      on-disk translation cache
  models.rs     model download and verification
  app_state.rs  helper events → state → overlay frame
  overlay/      AppKit panel (click-through, all Spaces, over fullscreen)
  tray.rs       menu-bar menu
  settings.rs
helper/         Chrome extension (manifest V3)
spikes/         throwaway experiments behind the design (audio tap, MT bake-off, panel)
docs/superpowers/   design specs and implementation plans
```

Planned next: an audio path for titles without any subtitle track (system-audio tap → VAD → ASR →
the same translation path). It has its own design in `docs/superpowers/specs/`.
