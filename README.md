# Subtrans

Translated Netflix subtitles on macOS, shown over the video. When a title has subtitles in your
language, Netflix's own track is shown as-is. Otherwise its English (or original-language) track is
translated on your Mac by TranslateGemma, ahead of the playhead, and cached.

Two parts:

- **`Subtrans.app`** (`app/`): a menu-bar app written in Rust. It draws a click-through subtitle bar
  that stays on top while Chrome is the active app, also in fullscreen, on the display that shows
  Chrome's window. It runs
  the translation model with llama.cpp on Metal. Nothing leaves the Mac.

  ![The Sub menu of Subtrans.app: status, model, player and Chrome lines, then the settings, with the target language list open](docs/images/subtrans-menu.png)

- **Subtrans Link** (`helper/`, called "the helper" below): a small Chrome extension, [in the Chrome Web Store](https://chromewebstore.google.com/detail/subtrans-link/mpfkljfjciobecokeiaafiodfnlmmkkg). It reads which subtitle tracks the Netflix
  player was given, downloads the chosen one, and reports the playback clock. It sends both to the
  app over `ws://127.0.0.1:47321`. It never touches the video, the audio, the DRM, or Netflix's
  requests. While the app is connected, it hides Netflix's own subtitle rendering.

How the pieces fit together, with diagrams: [How it works](#how-it-works).

## Requirements

| | Minimum | Recommended |
|---|---|---|
| Mac | Apple Silicon (M1 or newer). Intel Macs are not supported: the model runs on the Apple GPU through Metal | M2 Pro / M3 Pro or newer, for the 12B model |
| macOS | 14.2 (Sonoma) or later | the latest macOS |
| Memory (RAM) | 8 GB with the 4B model; 16 GB with 12B | 16 GB or more; 18 GB or more with 12B |
| Free disk | 3 GB for the 4B model; 8 GB more for 12B | 15 GB, to build from source as well |
| Browser | Google Chrome 116 or later | the latest Chrome |
| Network | once, to download the model (2.5 GB for 4B, 7.3 GB for 12B) | none afterwards |

What the numbers come from, measured on an M3 Pro with 18 GB:

- **Memory:** with the 4B model loaded, the app uses about 2.2 GB, almost all of it the model. The
  12B file alone is 7.3 GB. Chrome playing Netflix needs 1–2 GB more, so 8 GB is enough for 4B
  but tight, and 12B needs at least 16 GB.
- **Speed** (`mt-eval`, English → Bulgarian, lines translated 8 at a time with context): 4B takes
  0.6 s per line, 12B 1.6 s per line. A film has a new line every 2–3 s on average, and the app
  translates ahead of the playhead, so both keep up there. A base M1 or M2 has fewer GPU cores
  and is not measured yet; expect it to be roughly twice as slow, which is still enough for 4B.
- **Disk:** the 4B model is 2.5 GB, 12B 7.3 GB. Building from source needs the Command Line Tools,
  Rust, and about 6 GB for the build output in `target/`.
- **macOS 14.2:** the app's bundle requires it; it is the version that added the Core Audio
  process taps for the planned audio path.

## 1. Install the app

Paste this into Terminal. Nothing is compiled:

```bash
curl -fsSL https://raw.githubusercontent.com/zhecho/subtrans/main/install.sh | sh
```

It downloads the latest release, checks it, puts `Subtrans.app` in `/Applications` and starts it.
To read it first: [install.sh](install.sh).

Subtrans has no Dock icon and no window. Look for **Sub** in the menu bar at the top right of the
screen.

To start it at login: **System Settings → General → Login Items & Extensions**, click **+** under
"Open at Login" and choose `/Applications/Subtrans.app`.

### Update to the latest version

Run the same command again. It closes Subtrans, replaces the app and starts it. Settings, models and
cached translations are kept. **Sub → Version …** shows the version that is running.

### Download it in the browser instead

Get `Subtrans-macos-arm64.zip` from the [latest release](https://github.com/zhecho/subtrans/releases/latest),
unpack it and move `Subtrans.app` to `/Applications`. The app is not signed with an Apple developer
certificate, so macOS blocks it the first time you open it: go to **System Settings → Privacy &
Security**, scroll down and click **Open Anyway**.

### First start: the model

The app needs the TranslateGemma model file:

| Menu choice | File | Size |
|---|---|---|
| TranslateGemma 4B (default) | `translategemma-4b-it-Q4_K_M.gguf` | ≈ 2.5 GB |
| TranslateGemma 12B | `translategemma-12b-it-Q4_K_M.gguf` | ≈ 7.3 GB |

If the file is already in your Hugging Face cache, the app links it from there (`$HF_HUB_CACHE`,
else `$HF_HOME/hub`, else `~/.cache/huggingface/hub`). Otherwise it downloads it from Hugging Face.
Either way the file is checked against a pinned sha256.

The download starts as soon as the app starts. The **Model** line under Status in the **Sub** menu
shows it from the first second, for example "Model: downloading TranslateGemma 4B… 42%", then
"Model: loading TranslateGemma 4B…" and "Model: TranslateGemma 4B ready".

## 2. Install Subtrans Link in Chrome

1. Open [Subtrans Link in the Chrome Web Store](https://chromewebstore.google.com/detail/subtrans-link/mpfkljfjciobecokeiaafiodfnlmmkkg)
   in Chrome.
2. Click **Add to Chrome**, then **Add extension**.
3. Reload any Netflix tab that was already open, or open a new one. The helper is added only to
   pages loaded after it was installed.

If you loaded Subtrans Link from the repository before, click **Remove** on that copy in
`chrome://extensions` and turn Developer mode off. Keep only one copy: the app takes one
connection, so two copies would keep replacing each other.

**Updates load by themselves.** Chrome updates the extension from the store. The app is also built
with the Subtrans Link version in `helper/manifest.json` and sends it to the extension when they
connect; if Chrome runs another version, the extension asks the store for an update. The **Chrome**
line in the **Sub** menu shows the result:

| Chrome line | Meaning |
|---|---|
| `Subtrans Link 0.2.0 ✓` | Chrome runs the version this app was built for |
| `Subtrans Link 0.1.9, expected 0.2.0` | Chrome runs another version than this app was built for. The app still accepts the connection. If the extension is the older one, wait for the store's update or restart Chrome; if it is the newer one, [update the app](#update-to-the-latest-version). For a copy loaded unpacked, see [below](#load-it-from-the-repository-for-development) |
| `old helper, expected Subtrans Link 0.2.0` | An unpacked copy older than 0.2.0, which cannot update itself: remove it and install Subtrans Link from the store |
| `Subtrans Link not connected` | No Netflix tab is open, or the extension is off or not installed |

Each change also shows next to the menu-bar icon for 5 s, for example "Sub · Subtrans Link 0.2.0 ✓"
when you open Netflix.

### Load it from the repository (for development)

Only needed to change the helper's code. Remove or turn off the store copy first.

1. Go to `chrome://extensions` and turn on **Developer mode** (switch at the top right).
2. Click **Load unpacked** and choose the `helper` folder at the top of your clone, the one that
   holds `manifest.json`. Chrome runs the extension straight from this folder, so keep the clone
   where it is.

   To get the exact path, run this in the clone. It prints the path and copies it to the
   clipboard:

   ```bash
   echo "$PWD/helper" | tee /dev/stderr | pbcopy
   ```

   In the **Load unpacked** dialog, press **⌘ ⇧ G**, paste the path, press Enter, then click
   **Select**.

   Load it from the main clone, not from a copy under `.claude/worktrees/`. Those are temporary git
   worktrees made by Claude Code. Their folders are hidden (the name starts with a dot), they are
   ignored by git, and they are deleted when the work is merged, which would leave Chrome pointing
   at a folder that is gone. If you need a hidden folder in the dialog anyway, **⌘ ⇧ .** shows
   hidden files.
3. Check that it appears as **Subtrans Link** with ID `iieikaiajnclkfifliffhodopbjipcbb`. The ID is
   fixed by the `key` in `helper/manifest.json`; the store copy's ID is
   `mpfkljfjciobecokeiaafiodfnlmmkkg`. The app accepts connections only from these two.
4. Reload the open Netflix tabs.

When the app expects another version, an unpacked copy reloads itself from its folder and then
reloads the open Netflix tabs. It tries that once per version, so it cannot loop. If the version is
still wrong after that, Chrome loads it from another folder: load it unpacked again from this clone.

## 3. Use it

1. Make sure **Sub** is in the menu bar (Subtrans is running).
2. Play any title on netflix.com in Chrome. Netflix's own subtitles disappear and the Subtrans bar
   shows the lines instead.
3. A new title starts with dimmed English lines, which turn into translations within a few seconds.
   Translation starts at the playhead and works ahead. Translations are cached, so rewatching or
   restarting the app does not translate again.

The **Sub** menu:

| Item | What it does |
|---|---|
| Status: … | What the app is doing, for example `Ready`, `Subtrans Link not connected`, `Translating…`, `Netflix subtitles`, `No subtitles for this title`, `Model missing` |
| Model: … | What the translation model is doing: `downloading TranslateGemma 4B… 42%`, `loading TranslateGemma 4B…`, `TranslateGemma 4B ready`, or `… failed:` with the reason |
| Player: … | What the helper's last clock tick said, for example `▶ playing 1:02:03 · title 81522498 · last tick 0 s ago` or `⏸ paused 1:05 · …`; `no clock from the helper yet` before the first tick |
| Chrome: … | Which Subtrans Link Chrome runs and whether it is the one this app was built for (see section 2) |
| Enabled | Show or hide the subtitle bar |
| Only when Chrome is active | On by default. Subtitles hide while another app is active and return with Chrome. Turn it off to keep them on screen, for example for a movie on a second monitor while you work in another app |
| Target language | 19 languages; default Bulgarian |
| Model | TranslateGemma 4B (default) or 12B; switching unloads one model before loading the other |
| Show original | Adds the source line in smaller text under the translation |
| Show [sound descriptions] | On by default. Off hides the `[…]` parts of SDH subtitles: sounds (`[door slams]`), speaker names (`[Bob]`) and notes (`[speaking Spanish]`), and a subtitle that has nothing else. Takes effect at once, nothing is translated again |
| Font size | 22, 28 (default), 34, 40, and 48, 60, 72 for large monitors and TVs. A subtitle that would not fit in two lines at the chosen size is drawn smaller, so no words are lost |
| Version … | The running build, for example `Version 0.3.0 (3222b4c, 2026-12-25)`: the commit and its date. `-dirty` after the commit means it was built with uncommitted changes. Compare with `git log -1 --format='%h %cs'` |
| Quit Subtrans | Quits after the model is released |

When the title already has subtitles in the target language, they are shown as they are and the
menu says "Status: Netflix subtitles".

A status change (Netflix subtitles, No subtitles for this title, Model missing, an error) shows next to the menu-bar icon for 5 s, for example "Sub · Netflix subtitles", then the
icon reads "Sub" again. The menu keeps the current status. Fullscreen hides the menu bar, so in
fullscreen only the menu tells you.

Files:

| What | Where |
|---|---|
| Settings | `~/Library/Application Support/subtrans/settings.toml` |
| Models | `~/Library/Application Support/subtrans/models` (or `$SUBTRANS_DATA_DIR/models`) |
| Translation cache | `~/Library/Caches/subtrans/translations` |
| Subtitle files, as Netflix sent them (only with `SUBTRANS_SAVE_SUBTITLES=1`) | `~/Library/Caches/subtrans/subtitles` |
| Log | `~/Library/Logs/Subtrans/subtrans.log`; the previous run's in `subtrans.prev.log` |

The log names every line that could not be translated, with its text, the reason and its line
number in the subtitle file. Run the app from a terminal to see the log there as well:
`/Applications/Subtrans.app/Contents/MacOS/subtrans`. Set `RUST_LOG=debug` for more, and
`SUBTRANS_LLAMA_LOG=1` for llama.cpp's own log.

To debug with the whole subtitle file, quit Subtrans and start it from a terminal with
`SUBTRANS_SAVE_SUBTITLES=1 /Applications/Subtrans.app/Contents/MacOS/subtrans`. It then saves each
file it receives to `~/Library/Caches/subtrans/subtitles`. It is off otherwise: Netflix's terms of
use do not allow keeping copies of its content. Delete the files when you are done, and never
commit or share them:

```bash
rm -rf ~/Library/Caches/subtrans/subtitles
```

### Troubleshooting

- **The subtitles disappear when I click another app.** That is the default. To keep them on screen,
  turn off **Sub → Only when Chrome is active**.
- **The menu says "Subtrans Link not connected" while Netflix plays.** Check that Subtrans Link
  is enabled in `chrome://extensions`, then reload the Netflix tab. The helper retries the connection every
  1–30 s, so it also connects on its own once the app runs.
- **The menu says "Status: Error" and the menu-bar icon "Sub · Error: Port 47321 in use".**
  Something else holds the port: another Subtrans, `helper_probe`, or the e2e test. Check with
  `lsof -nP -iTCP:47321`, quit it, and start Subtrans again.

### Uninstall

Quit Subtrans from its menu, then:

```bash
rm -rf /Applications/Subtrans.app
rm -rf ~/Library/Application\ Support/subtrans ~/Library/Caches/subtrans
```

Remove Subtrans Link with **Remove** on its card in `chrome://extensions`.

## How it works

### The big picture

Netflix's video and audio are DRM-protected, and Subtrans leaves them alone. It works with what the
Netflix player itself downloads in the clear: the subtitle file and the position of the `<video>`
element. Everything else happens on the Mac.

```mermaid
flowchart TB
    subgraph Chrome["Google Chrome: netflix.com tab"]
        direction TB
        NP["Netflix player<br>(video, audio, DRM: untouched)"]
        PH["page-hook.js + tracks.js<br>page world, read-only"]
        RL["relay.js<br>extension world"]
        NP -- "manifest JSON<br>video events" --> PH
        PH -- "window.postMessage" --> RL
    end
    SW["sw.js<br>helper service worker"]
    RL -- "chrome.runtime messages" --> SW
    subgraph App["Subtrans.app"]
        direction TB
        BR["bridge<br>WebSocket server"]
        ST["app state<br>cues, clock, status"]
        MT["translation worker<br>TranslateGemma via llama.cpp, Metal"]
        OV["overlay panel + Sub menu"]
        BR --> ST
        ST -- "jobs + playhead" --> MT
        MT -- "translated lines" --> OV
        ST -- "line at the playhead" --> OV
    end
    SW <-- "ws://127.0.0.1:47321<br>Origin = the helper's IDs only" --> BR
    MT <--> CA[("translation cache<br>~/Library/Caches/subtrans")]
    MT <--> MD[("model file<br>~/Library/Application Support/subtrans")]
```

| Piece | Runs in | Job |
|---|---|---|
| `page-hook.js`, `tracks.js` | the Netflix page, before the player starts | Watch the subtitle track list as Netflix parses it, pick a track, download it, report the video clock. Hide Netflix's own subtitle layer while the app is connected. |
| `relay.js` | the extension's isolated world in the same tab | Pass messages between the page and the service worker. |
| `sw.js` | the helper's service worker | Hold the one WebSocket to the app. Reconnect with back-off (1, 2, 4 … 30 s). Ping every 20 s so Chrome doesn't stop the worker during a long pause. |
| `Subtrans.app` | a menu-bar app, no Dock icon | Parse subtitles, translate ahead of the playhead, cache, draw the overlay. |

### What happens when you press play

```mermaid
sequenceDiagram
    autonumber
    participant N as Netflix player
    participant H as Helper (page-hook + relay + sw)
    participant A as Subtrans.app
    participant W as Translation worker
    participant O as Overlay
    A-->>H: config: target language (sent on every connect)
    N->>N: JSON.parse(manifest with textTracks)
    N-->>H: the parsed manifest is read, not changed
    H->>H: pick a track (target language, else English, else original)
    H->>N: fetch the subtitle file (same URL the player uses)
    H->>A: subtitles {movie_id, lang, format, body}
    A->>A: parse TTML / WebVTT into cues, hash the file
    alt track is already in the target language
        A->>O: show Netflix's lines as they are
    else needs translating
        A->>W: Load {cues, cache key} + Playhead
        W->>W: cached lines first, then translate from the playhead
    end
    loop every 250 ms while playing, and on play, pause, seek, rate change, and on connect
        H->>A: clock {movie_id, current_time_s, playing, rate}
        A->>W: Playhead
    end
    loop every 100 ms
        O->>A: which line is at the playhead now?
        A-->>O: translated line, dimmed original while pending, or nothing
    end
```

The helper never asks Netflix for anything new. It reads the manifest the player already received
and downloads the same subtitle file the player would download.

### Choosing the subtitle track

Netflix sends a list of text tracks per title. Only some of them come with download URLs at first
("hydrated"), and more can arrive later, so the helper merges updates per title and picks again each
time.

```mermaid
flowchart TD
    M["Track list for the title<br>(merged across updates)"] --> U{"Usable tracks?<br>a URL in a supported format,<br>not forced-narrative, not the 'off' track"}
    U -- none --> NS["send no_subtitles<br>menu: No subtitles for this title"]
    U -- yes --> T{"Target language there?"}
    T -- yes --> N1["send it, native<br>app shows it as is"]
    T -- no --> E{"English there?"}
    E -- yes --> S1["send English<br>app translates it"]
    E -- no --> O{"Original audio<br>language there?"}
    O -- yes --> S2["send it<br>app translates it"]
    O -- no --> S3["send the first non-CC track<br>(else the first track)<br>app translates it"]
```

Within one language, the exact code wins over a regional variant, and subtitles are preferred over closed captions (CC). The format is chosen in this
order: `webvtt-lssdh-ios8`, `dfxp-ls-sdh`, `simplesdh`, `imsc1.1`.

### Translation: playhead first, in blocks with context

The worker never translates a whole film before you can watch. It always takes the next block of up
to **8** lines that still need translating, in this order:

```mermaid
flowchart LR
    P1["1 - lines from the playhead<br>to 2 minutes ahead"] --> P2["2 - lines after<br>those 2 minutes"] --> P3["3 - lines before<br>the playhead"]
```

While the video is paused, the worker does step 1 only: it translates the next 2 minutes, saves them
to the cache, then waits, so the GPU rests during a pause. Until the first clock tick arrives the
app treats the video as paused; the helper sends the clock as soon as it connects, also after the
app restarts while the video is paused. Pressing play continues with steps 2
and 3. A seek sends a new playhead, so a jump of 20 minutes moves the work to the new spot at
once, also while paused. A new title or a new target language starts a new job, and results of the old job can't
reach the new one.

Each block goes to the model as numbered lines, with **3** lines of context on each side so names,
gender and tone stay consistent:

```mermaid
flowchart TD
    B["Block: 3 context + up to 8 target + 3 context lines<br>numbered prompt, line breaks sent as a br tag<br>llama.cpp on Metal"] --> C{"Same number of<br>numbered lines back?"}
    C -- yes --> K["for each target line: put two-speaker breaks back,<br>then check it: not empty, right script (Cyrillic for bg),<br>no word half in Latin letters, not a copy of the English, no prompt text leaked"]
    C -- no --> R["retry each target line alone<br>(with its context, same repair and checks)"]
    K -- "line passes" --> S[("save to the cache<br>(atomic write), shown when<br>the playhead gets there")]
    K -- "line fails" --> R
    R -- passes --> S
    R -- "fails again" --> F["line marked failed<br>(stays as the dimmed original)"]
```

For Bulgarian the block also carries hints, because Bulgarian shows what English does not
(`app/src/mt/hints.rs`):

- **ти or вие:** every block starts with an example line in the right tone and the translations of the
  lines before it, and the model goes on from there. The tone is "ти", or "вие" when someone nearby is
  addressed as sir, ma'am, officer, doctor, Mr. … (English subtitles only).
- **Gender of the speaker:** the model takes it from a name in brackets, such as `[Laura]`. When her
  sentence goes on in the next subtitle, the name is repeated for the model and taken off the
  translation again. Lines without any name stay a guess.

The cache has one JSON file per **title + track language + subtitle file hash + model + target
language + prompt version**. Rewatching, restarting the app, or switching back to a model you used
before reuses what was already translated. A different subtitle file, model or language gets its
own file.

### The clock: keeping lines in sync

The helper reports the video position at most every 250 ms. Between reports the app runs the clock
forward itself, so the overlay (redrawn every 100 ms) stays smooth.

```mermaid
flowchart TD
    T["clock tick from the helper"] --> Q{"Same movie_id<br>as before?"}
    Q -- no --> NM["new title: drop the old title's lines at once"]
    Q -- yes --> J{"Position differs from the<br>predicted one by more than 1.5 s?"}
    J -- yes --> SK["seek: the worker re-prioritises<br>from the new spot"]
    J -- no --> CT["continuous"]
    NM --> A["new anchor: position, time, playing, rate"]
    SK --> A
    CT --> A
    A --> X["position = anchor + elapsed × rate<br>paused: frozen<br>no tick for more than 1 s: stops at +1 s<br>(rebuffering, the picture is frozen too)"]
```

A line is shown only when all of these hold:

- the helper is connected;
- the clock is on the same title as the loaded subtitles, so no line from a previous episode can
  appear;
- the position is inside a cue (or several overlapping cues, which are shown together);
- for a translation, the worker's line matches the current subtitle file.

### Inside the app

```mermaid
flowchart TB
    subgraph T1["bridge thread (tokio)"]
        WS["WebSocket: Origin check,<br>one live session"]
    end
    subgraph T2["dispatch thread"]
        HE["handle_event: subtitles,<br>clock, connect / disconnect"]
    end
    subgraph T3["mt-worker thread"]
        LM["model loaded and used<br>only on this thread"]
    end
    subgraph T0["main thread (AppKit)"]
        TM["100 ms timer:<br>poll the menu, compute the frame,<br>draw the panel, follow Chrome's display"]
    end
    WS -- "events" --> HE
    HE -- "Load / Playhead / Clear" --> LM
    LM -- "translations" --> SS[("shared subtitle state")]
    HE --> UI[("UI state")]
    UI --> TM
    SS --> TM
    TM -- "model changed in the menu" --> SL["worker slot:<br>stop the old model, then start the new one,<br>one switch at a time"]
    SL --> LM
```

- **One model in memory.** Switching between 4B and 12B stops the old worker, which finishes its
  current block and releases the model, before the new one loads. Quick switches are serialized and
  the last choice wins.
- **Quit** stops the worker and waits for it, so the model's Metal resources are released before
  the process exits.
- **The overlay** is a non-activating, click-through `NSPanel` at status-window level that joins
  every Space. That is why it stays visible over fullscreen Chrome while clicks go to the player.
  Once a second it moves to the display that shows most of Chrome's front window. It hides while an
  app other than Chrome is active, unless that is turned off in the menu; translation continues.

### What it does not touch

| Never | Instead |
|---|---|
| Video or audio streams, the DRM module, decryption | Uses the subtitle file and the `<video>` element's position only |
| Netflix's requests | Reads the parsed manifest. `JSON.parse` / `Response.json` are wrapped read-only and return the value unchanged |
| Your Netflix login | You log in yourself, as always |
| The network, for translation | The model runs locally. The only download is the model file, once, from Hugging Face |
| Other web pages or local programs | The app accepts a WebSocket only from Subtrans Link's two extension IDs (the store copy and the unpacked one), on `127.0.0.1` |

## Build from source

Only needed to change the app; to use it, see [Install the app](#1-install-the-app).

### Install the build tools (once)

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

### Build and install

```bash
git clone https://github.com/zhecho/subtrans.git
cd subtrans/app
cargo bundle --release --bin subtrans --format osx
```

The first build compiles llama.cpp and takes several minutes. The bundle is written to
`target/release/bundle/osx/Subtrans.app` at the repository root.

Install and start it:

```bash
cp -R ../target/release/bundle/osx/Subtrans.app /Applications/
open /Applications/Subtrans.app
```

### Update a source build

From the repository root, quit Subtrans (**Sub → Quit Subtrans**), then:

```bash
git pull
cd app && cargo bundle --release --bin subtrans --format osx && cd ..
rm -rf /Applications/Subtrans.app && cp -R target/release/bundle/osx/Subtrans.app /Applications/
open /Applications/Subtrans.app
```

`rm -rf` first, because `cp -R` onto an existing bundle copies into it instead of replacing it.
**Sub → Version …** shows the commit that is running.

## Tests

```bash
cargo test -p subtrans                      # unit and integration tests
node --test helper/                         # helper: track selection and service-worker keepalive
node --test tools/pack-helper/              # Web Store package: manifest without key, files
node --test tools/install.test.mjs          # install.sh, in a temporary folder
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
- `cargo run -p subtrans --example overlay_demo`: shows the overlay with a fixed line. Add
  `-- --only-over-chrome` to hide it while another app is active, as the app does.
- `cd tools/readme-pdf && npm ci && npm run pdf`: writes this README with its diagrams drawn to
  `build/README.pdf` (an HTML copy is written next to it). It prints with your installed Google
  Chrome; set `CHROME` to use another Chrome or Chromium. `node build.mjs <in.md> <out.pdf>` converts
  any other Markdown file.

## Layout

```
app/src/
  bin/subtrans.rs   the app: threads for bridge, dispatch, translation; AppKit on the main thread
  bin/mt-eval.rs    model speed and quality gate
  bridge.rs         WebSocket server for the helper (origin-checked, keepalive)
  subs.rs           TTML / WebVTT / SRT parsing
  clock.rs          playback clock (seek / new-title detection, stops when ticks stop)
  mt/               TranslateGemma prompt, numbered blocks with context, Bulgarian hints, validation, llama.cpp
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
tools/readme-pdf/   README → PDF with the Mermaid diagrams drawn
tools/pack-helper/  Subtrans Link → Chrome Web Store zip
tools/helper-icons/ Subtrans Link icons and the store's promo tile
tools/store-screenshot/ screenshot → 1280 × 800 and 640 × 400 store images
tools/publish-github.sh  publish master to the public GitHub repository
tools/build-release.sh   build the files install.sh downloads
tools/publish-store.sh   upload Subtrans Link to the Chrome Web Store
tools/third-party-notices.mjs  license texts of the libraries in the app
install.sh          install or update Subtrans.app without compiling
spikes/             throwaway experiments behind the design (audio tap, MT bake-off, panel)
docs/superpowers/   design specs and implementation plans (private: not published to GitHub)
```

Planned next: an audio path for titles without any subtitle track (system-audio tap → VAD → ASR →
the same translation path). It has its own design in `docs/superpowers/specs/`, which is kept in the private repository.

## License

Apache License 2.0, see [LICENSE](LICENSE). Privacy policy of Subtrans Link: [PRIVACY.md](PRIVACY.md).
