//! Decides which subtitle cues to translate next (playhead first), and the worker thread that does it.

use crate::cache::{CacheKey, TranslationCache};
use crate::mt::{LangPair, MtError, Translator, translate_block_after};
use crate::subs::Cue;
use std::ops::Range;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

pub const BLOCK: usize = 8;
pub const CONTEXT: usize = 3;
pub const AHEAD_MS: u64 = 120_000;

pub struct Scheduler {
    cues: Vec<Cue>,
    cache: TranslationCache,
    failed: Vec<bool>,
}

impl Scheduler {
    pub fn new(cues: Vec<Cue>, cache: TranslationCache) -> Self {
        let failed = vec![false; cues.len()];
        Self { cues, cache, failed }
    }

    pub fn cues(&self) -> &[Cue] {
        &self.cues
    }

    pub fn translation(&self, idx: usize) -> Option<&str> {
        self.cache.get(idx)
    }

    pub fn failed(&self, idx: usize) -> bool {
        self.failed.get(idx).copied().unwrap_or(false)
    }

    fn open(&self, i: usize) -> bool {
        self.translation(i).is_none() && !self.failed(i)
    }

    /// Up to `BLOCK` consecutive open cues starting at `start`.
    fn block_from(&self, start: usize) -> Range<usize> {
        let mut end = start;
        while end < self.cues.len() && end - start < BLOCK && self.open(end) {
            end += 1;
        }
        start..end
    }

    /// The next block to translate: the `AHEAD_MS` from the playhead first, then the rest after
    /// it, then the lines before it. While paused only the first part, so the GPU rests once the
    /// lines the viewer sees next are done.
    pub fn next_block(&self, playhead_ms: u64, playing: bool) -> Option<Range<usize>> {
        let horizon = playhead_ms + AHEAD_MS;
        let pick = |pred: &dyn Fn(&Cue) -> bool| {
            (0..self.cues.len()).find(|&i| self.open(i) && pred(&self.cues[i])).map(|i| self.block_from(i))
        };
        let ahead = pick(&|c| c.end_ms >= playhead_ms && c.start_ms <= horizon);
        if !playing {
            return ahead;
        }
        ahead.or_else(|| pick(&|c| c.start_ms > horizon)).or_else(|| pick(&|c| c.end_ms < playhead_ms))
    }

    /// The translations of up to `CONTEXT` lines right before `start`, in order.
    fn translated_before(&self, start: usize) -> Vec<String> {
        let mut run: Vec<String> = (start.saturating_sub(CONTEXT)..start).rev().map_while(|i| self.translation(i).map(str::to_string)).collect();
        run.reverse();
        run
    }

    /// Store results for `range`; a `None` marks that cue failed for this session.
    pub fn apply(&mut self, range: Range<usize>, results: Vec<Option<String>>) {
        for (i, r) in range.zip(results) {
            match r {
                Some(text) => self.cache.put(i, text),
                None => self.failed[i] = true,
            }
        }
    }

    pub fn flush(&self) -> std::io::Result<()> {
        self.cache.flush()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EngineState {
    #[default]
    Loading,
    /// Fetching the model file: percent done.
    Downloading(u8),
    Ready,
    Failed(String),
}

#[derive(Default)]
pub struct SubtitleState {
    pub scheduler: Option<Scheduler>,
    pub generation: u64,
    pub engine: EngineState,
}

pub enum WorkerCmd {
    Load { cues: Vec<Cue>, key: CacheKey, pair: LangPair },
    /// Playback position, and whether the video plays (paused: translate only the next 2 minutes).
    Playhead { ms: u64, playing: bool },
    Clear,
}

/// Runs on its own thread until `rx` disconnects. The model is loaded here (llama.cpp models stay on
/// the thread that created them) and dropped before returning.
pub fn run_worker(
    rx: Receiver<WorkerCmd>,
    shared: Arc<Mutex<SubtitleState>>,
    cache_dir: &Path,
    load: impl FnOnce() -> Result<Box<dyn Translator>, MtError>,
    on_update: impl Fn(),
) {
    let mut translator = match load() {
        Ok(t) => {
            shared.lock().unwrap().engine = EngineState::Ready;
            Some(t)
        }
        Err(e) => {
            log::error!("translator failed to load: {e}");
            shared.lock().unwrap().engine = EngineState::Failed(e.to_string());
            None
        }
    };
    on_update();

    // Paused until a clock tick says it plays: a title that arrives before any tick gets only its
    // first 2 minutes, so a paused video never keeps the GPU busy.
    let mut playhead = (0u64, false);
    let mut job: Option<(Vec<String>, LangPair)> = None;
    let mut idle = false;
    let apply_cmd = |cmd: WorkerCmd, playhead: &mut (u64, bool), job: &mut Option<(Vec<String>, LangPair)>| {
        let mut st = shared.lock().unwrap();
        match cmd {
            WorkerCmd::Load { cues, key, pair } => {
                let texts = cues.iter().map(|c| c.text.clone()).collect();
                let cache = TranslationCache::open(cache_dir, &key).unwrap_or_else(|e| {
                    log::warn!("translation cache unavailable: {e}");
                    TranslationCache::open(&std::env::temp_dir(), &key).expect("temp cache")
                });
                log::info!("worker: new job, {} lines, {} → {}", cues.len(), pair.source, pair.target);
                st.scheduler = Some(Scheduler::new(cues, cache));
                st.generation += 1;
                *job = Some((texts, pair));
                playhead.0 = 0;
            }
            WorkerCmd::Clear => {
                st.scheduler = None;
                st.generation += 1;
                *job = None;
            }
            WorkerCmd::Playhead { ms, playing } => {
                if playing != playhead.1 {
                    log::info!("worker: video {} at {} ms", if playing { "plays" } else { "paused" }, ms);
                }
                *playhead = (ms, playing);
            }
        }
    };

    loop {
        // Take every queued command so we act on the newest title and playhead. A closed channel
        // means the app is quitting or switching models: stop now, not after the whole title.
        loop {
            match rx.try_recv() {
                Ok(cmd) => apply_cmd(cmd, &mut playhead, &mut job),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    drop(translator);
                    return;
                }
            }
        }
        let next = {
            let st = shared.lock().unwrap();
            match (&translator, &job, &st.scheduler) {
                (Some(_), Some(_), Some(s)) => s.next_block(playhead.0, playhead.1).map(|r| (s.translated_before(r.start), r, st.generation)),
                _ => None,
            }
        };
        let Some((before, range, generation)) = next else {
            if !idle {
                idle = true;
                let why = if translator.is_none() {
                    "no model"
                } else if job.is_none() {
                    "no title"
                } else if playhead.1 {
                    "all lines done"
                } else {
                    "paused, the next 2 minutes are done"
                };
                log::info!("worker: idle ({why})");
            }
            match rx.recv() {
                Ok(cmd) => {
                    apply_cmd(cmd, &mut playhead, &mut job);
                    continue;
                }
                Err(_) => break,
            }
        };
        idle = false;
        log::debug!("worker: translating lines {range:?}");
        let (texts, pair) = job.as_ref().expect("job present when a block was picked");
        let t = translator.as_mut().expect("translator present when a block was picked");
        let results = translate_block_after(t.as_mut(), pair, texts, range.clone(), CONTEXT, &before);

        let mut st = shared.lock().unwrap();
        if st.generation != generation {
            continue; // title changed while translating: discard
        }
        if let Some(s) = st.scheduler.as_mut() {
            s.apply(range, results);
            if let Err(e) = s.flush() {
                log::warn!("could not write translation cache: {e}");
            }
        }
        drop(st);
        on_update();
    }
    drop(translator);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{CacheKey, TranslationCache};
    use crate::mt::{MtError, Translator};
    use crate::subs::Cue;
    use std::sync::mpsc;
    use std::time::Duration;

    fn cues(n: usize, prefix: &str) -> Vec<Cue> {
        (0..n)
            .map(|i| Cue { start_ms: 3000 * i as u64, end_ms: 3000 * i as u64 + 2500, text: format!("{prefix}{i}") })
            .collect()
    }
    fn key(movie: &str) -> CacheKey {
        CacheKey {
            movie_id: movie.into(),
            track_lang: "en".into(),
            file_sha256: movie.into(),
            model_id: "fake".into(),
            target_lang: "bg".into(),
            prompt_version: 1,
        }
    }
    fn sched(n: usize, dir: &std::path::Path) -> Scheduler {
        Scheduler::new(cues(n, "c"), TranslationCache::open(dir, &key("m")).unwrap())
    }
    fn ok(range: std::ops::Range<usize>) -> Vec<Option<String>> {
        range.map(|i| Some(format!("БГ-{i}"))).collect()
    }

    #[test]
    fn translated_before_stops_at_a_gap() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = sched(30, dir.path());
        assert!(s.translated_before(0).is_empty() && s.translated_before(10).is_empty());
        s.apply(5..10, ok(5..10));
        assert_eq!(s.translated_before(10), ["БГ-7", "БГ-8", "БГ-9"]);
        assert_eq!(s.translated_before(6), ["БГ-5"]);
        assert!(s.translated_before(11).is_empty());
    }

    #[test]
    fn first_block_starts_at_playhead() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(sched(30, dir.path()).next_block(45_000, true), Some(15..23));
    }

    #[test]
    fn seek_reprioritises() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = sched(30, dir.path());
        s.apply(15..23, ok(15..23));
        assert_eq!(s.translation(15), Some("БГ-15"));
        assert_eq!(s.next_block(600_000, true), Some(0..8));
    }

    #[test]
    fn ahead_window_then_rest() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = sched(100, dir.path());
        // cues 0..=40 start within 120 s of playhead 0
        for start in (0..41).step_by(BLOCK) {
            let r = s.next_block(0, true).unwrap();
            assert_eq!(r.start, start);
            s.apply(r.clone(), ok(r));
        }
        // The block that started inside the window (at 40) ran on to 47; the rest follows.
        assert_eq!(s.next_block(0, true), Some(48..56));
    }

    #[test]
    fn paused_translates_only_the_next_two_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = sched(100, dir.path());
        for start in (0..41).step_by(BLOCK) {
            let r = s.next_block(0, false).unwrap();
            assert_eq!(r.start, start);
            s.apply(r.clone(), ok(r));
        }
        assert_eq!(s.next_block(0, false), None, "paused: nothing past the 2-minute window");
        assert_eq!(s.next_block(0, true), Some(48..56), "playing again: the rest follows");
    }

    #[test]
    fn failed_cues_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = sched(30, dir.path());
        s.apply(0..8, vec![None; 8]);
        assert!(s.failed(3));
        assert_eq!(s.next_block(0, true), Some(8..16));
    }

    /// Translates `[n] cN` → `[n] БГ-N`; each call waits for a token on `gate` and reports on `started`.
    struct Gated {
        gate: mpsc::Receiver<()>,
        started: mpsc::Sender<()>,
    }
    impl Translator for Gated {
        fn complete(&mut self, prompt: &str, _max: u32) -> Result<String, MtError> {
            let _ = self.started.send(());
            self.gate.recv().map_err(|e| MtError::Inference(e.to_string()))?;
            let body = prompt.split("\n\n\n").nth(1).unwrap().split("<end_of_turn>").next().unwrap();
            Ok(body.replace("] c", "] БГ-"))
        }
        fn model_id(&self) -> &str {
            "fake"
        }
    }

    struct Slow(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl Translator for Slow {
        fn complete(&mut self, prompt: &str, _max: u32) -> Result<String, MtError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            // Echo numbered lines back as "BG" translations.
            let n = prompt.split("<end_of_turn>").next().unwrap().matches("\n[").count().max(1);
            Ok((1..=n).map(|i| format!("[{i}] Здравей {i}")).collect::<Vec<_>>().join("\n"))
        }
        fn model_id(&self) -> &str {
            "slow"
        }
    }

    #[test]
    fn worker_stops_when_its_channel_closes() {
        // Quit and model switches drop the sender and join: the worker must stop after the
        // block in flight, not translate the rest of the title first.
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().to_path_buf();
        let shared = Arc::new(Mutex::new(SubtitleState::default()));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let worker_calls = calls.clone();
        let handle = std::thread::spawn(move || {
            run_worker(cmd_rx, shared, &cache_dir, move || Ok(Box::new(Slow(worker_calls)) as Box<dyn Translator>), || {})
        });
        let pair = crate::mt::LangPair { source: "en".into(), target: "bg".into() };
        cmd_tx.send(WorkerCmd::Load { cues: cues(400, "c"), key: key("A"), pair }).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        drop(cmd_tx);
        let started = std::time::Instant::now();
        handle.join().unwrap();
        assert!(started.elapsed() < Duration::from_millis(500), "join took {:?}", started.elapsed());
        assert!(calls.load(std::sync::atomic::Ordering::SeqCst) < 20, "kept translating after the channel closed");
    }

    #[test]
    fn paused_worker_idles_after_the_window_and_resumes_on_play() {
        paused_worker_case(true);
    }

    #[test]
    fn worker_without_a_clock_counts_as_paused() {
        // The helper's first tick can come after the subtitles (or be lost while it connects).
        paused_worker_case(false);
    }

    fn paused_worker_case(send_pause: bool) {
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().to_path_buf();
        let shared = Arc::new(Mutex::new(SubtitleState::default()));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (worker_calls, worker_shared) = (calls.clone(), shared.clone());
        let handle = std::thread::spawn(move || {
            run_worker(cmd_rx, worker_shared, &cache_dir, move || Ok(Box::new(Slow(worker_calls)) as Box<dyn Translator>), || {})
        });
        let pair = crate::mt::LangPair { source: "en".into(), target: "bg".into() };
        cmd_tx.send(WorkerCmd::Load { cues: cues(400, "c"), key: key("P"), pair }).unwrap();
        if send_pause {
            cmd_tx.send(WorkerCmd::Playhead { ms: 0, playing: false }).unwrap();
        }
        let count = || calls.load(std::sync::atomic::Ordering::SeqCst);
        let translated = |i: usize| shared.lock().unwrap().scheduler.as_ref().is_some_and(|s| s.translation(i).is_some());
        // Cues start every 3 s, so the window from 0:00 holds cues 0..=40 (blocks up to cue 47).
        std::thread::sleep(Duration::from_millis(600));
        let idle = count();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(count(), idle, "paused worker kept translating");
        assert!(translated(47) && !translated(48), "paused: exactly the 2-minute window is done");

        cmd_tx.send(WorkerCmd::Playhead { ms: 0, playing: true }).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(count() > idle && translated(48), "play resumes the rest of the title");
        drop(cmd_tx);
        handle.join().unwrap();
    }

    #[test]
    fn stale_generation_discarded() {
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().to_path_buf();
        let shared = Arc::new(Mutex::new(SubtitleState::default()));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (gate_tx, gate_rx) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::channel();
        let (upd_tx, upd_rx) = mpsc::channel();
        let worker_shared = shared.clone();
        let handle = std::thread::spawn(move || {
            run_worker(
                cmd_rx,
                worker_shared,
                &cache_dir,
                move || Ok(Box::new(Gated { gate: gate_rx, started: started_tx }) as Box<dyn Translator>),
                move || {
                    let _ = upd_tx.send(());
                },
            )
        });
        let pair = crate::mt::LangPair { source: "en".into(), target: "bg".into() };
        upd_rx.recv_timeout(Duration::from_secs(3)).expect("model-loaded update");

        cmd_tx.send(WorkerCmd::Load { cues: cues(10, "c"), key: key("A"), pair: pair.clone() }).unwrap();
        started_rx.recv_timeout(Duration::from_secs(3)).expect("A's first block started");
        // Title changes while A's block is in flight.
        cmd_tx.send(WorkerCmd::Clear).unwrap();
        let b: Vec<Cue> = cues(10, "c").into_iter().map(|mut c| { c.text = c.text.replace('c', "c1"); c }).collect();
        cmd_tx.send(WorkerCmd::Load { cues: b, key: key("B"), pair }).unwrap();
        for _ in 0..50 {
            let _ = gate_tx.send(());
        }
        // Commands reach the worker between blocks: A's in-flight block lands on A (its own title),
        // then B loads. Wait for the update that carries B's first translations.
        let b_ready = || {
            let st = shared.lock().unwrap();
            st.scheduler.as_ref().is_some_and(|s| s.cues()[0].text == "c10" && s.translation(0).is_some())
        };
        for _ in 0..10 {
            if b_ready() {
                break;
            }
            upd_rx.recv_timeout(Duration::from_secs(3)).expect("B produced an update");
        }
        {
            let st = shared.lock().unwrap();
            let s = st.scheduler.as_ref().expect("B loaded");
            assert_eq!(s.cues()[0].text, "c10", "B is the current title");
            for i in 0..8 {
                assert_ne!(s.translation(i), Some(format!("БГ-{i}").as_str()), "stale A result at {i}");
            }
            assert_eq!(s.translation(0), Some("БГ-10"));
            assert_eq!(st.engine, EngineState::Ready);
        }
        drop(cmd_tx);
        handle.join().unwrap();
    }
}
