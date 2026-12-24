//! Translate dialogue in numbered blocks with surrounding context; validate and retry per line.

use super::{Translator, hints};
use super::prompt::{LangPair, build_prompt, check_translation, number_block, parse_numbered, restore_speaker_breaks};
use std::ops::Range;

/// Generation budget per subtitle line (Bulgarian subtitle lines are well under this).
const MAX_TOKENS_PER_LINE: u32 = 96;
/// How many lines before a block can make its tone polite.
const POLITE_BEFORE: usize = 8;

fn window(len: usize, targets: &Range<usize>, context: usize) -> Range<usize> {
    targets.start.saturating_sub(context)..(targets.end + context).min(len)
}

/// Translate `lines` as one numbered block; the error says why the model's answer is unusable.
/// `known` holds the translations of the first lines: the model goes on after them.
fn run_block(t: &mut dyn Translator, pair: &LangPair, lines: &[String], known: &[String]) -> Result<Vec<String>, String> {
    let mut prompt = build_prompt(pair, &number_block(lines));
    let start = if known.is_empty() { String::new() } else { number_block(known) + "\n" };
    prompt.push_str(&start);
    let raw = t.complete(&prompt, MAX_TOKENS_PER_LINE * (lines.len() - known.len()) as u32).map_err(|e| format!("model: {e}"))?;
    parse_numbered(&(start + &raw), lines.len()).map_err(|e| format!("{e:?} in {raw:?}"))
}

/// Translate `targets` with `context` lines around them; returns the target lines only. With hints
/// (see `hints`), `done` gives the lines translated already, so that the tone does not change.
fn run_targets(
    t: &mut dyn Translator,
    pair: &LangPair,
    cues: &[String],
    targets: Range<usize>,
    context: usize,
    done: &dyn Fn(usize) -> Option<String>,
) -> Result<Vec<String>, String> {
    let mut win = window(cues.len(), &targets, context);
    if !hints::supported(&pair.target) {
        return Ok(run_block(t, pair, &cues[win.clone()], &[])?[targets.start - win.start..][..targets.len()].to_vec());
    }
    let (mut lines, mut known) = (Vec::new(), Vec::new());
    if pair.source == "en" {
        let near = targets.start.saturating_sub(POLITE_BEFORE)..win.end;
        let (en, translated) = hints::tone_example(cues[near].iter().any(|c| hints::polite_address(c)));
        lines.push(en.to_string());
        known.push(translated.to_string());
    }
    let before: Vec<String> = (win.start..targets.start).rev().map_while(done).collect();
    if !before.is_empty() {
        win.start = targets.start - before.len();
        known.extend(before.into_iter().rev());
    }
    let first = lines.len() + targets.start - win.start;
    let speakers: Vec<Option<&str>> = targets.clone().map(|i| hints::carried_speaker(cues, i)).collect();
    lines.extend(win.clone().map(|i| match i.checked_sub(targets.start).and_then(|n| speakers.get(n).copied().flatten()) {
        Some(name) => format!("[{name}] {}", cues[i]),
        None => cues[i].clone(),
    }));
    let parsed = run_block(t, pair, &lines, &known)?;
    Ok(parsed[first..][..targets.len()]
        .iter()
        .zip(speakers)
        .map(|(text, speaker)| if speaker.is_some() { hints::drop_label(text).to_string() } else { text.clone() })
        .collect())
}

pub fn translate_block(
    t: &mut dyn Translator,
    pair: &LangPair,
    cues: &[String],
    targets: Range<usize>,
    context: usize,
) -> Vec<Option<String>> {
    translate_block_after(t, pair, cues, targets, context, &[])
}

/// `translate_block`, given the translations of the lines right before `targets` (the last one is
/// the line before the block).
pub fn translate_block_after(
    t: &mut dyn Translator,
    pair: &LangPair,
    cues: &[String],
    targets: Range<usize>,
    context: usize,
    before: &[String],
) -> Vec<Option<String>> {
    let targets = targets.start.min(cues.len())..targets.end.min(cues.len());
    let mut out: Vec<Option<String>> = vec![None; targets.len()];
    let earlier = |i: usize| (targets.start - i).checked_sub(1).and_then(|n| before.iter().rev().nth(n).cloned());
    let accept = |i: usize, got: &str| {
        let got = restore_speaker_breaks(&cues[i], got);
        match check_translation(&cues[i], &got, &pair.target) {
            Ok(()) => Ok(got),
            Err(r) => Err(format!("{r:?}: {got:?}")),
        }
    };

    let mut retry = Vec::new();
    match run_targets(t, pair, cues, targets.clone(), context, &earlier) {
        Ok(parsed) => {
            for i in targets.clone() {
                match accept(i, &parsed[i - targets.start]) {
                    Ok(ok) => out[i - targets.start] = Some(ok),
                    Err(why) => {
                        log::debug!("line {i} retried alone ({why})");
                        retry.push(i);
                    }
                }
            }
        }
        Err(why) => {
            log::debug!("lines {targets:?} retried one by one ({why})");
            retry.extend(targets.clone());
        }
    }
    for i in retry {
        // Last, the line without its neighbours: a sentence split over several cues makes the
        // model join them, so every numbered window around it comes back a line short.
        let done = |j: usize| if j < targets.start { earlier(j) } else { out[j - targets.start].clone() };
        let got = run_targets(t, pair, cues, i..i + 1, context, &done).and_then(|parsed| accept(i, &parsed[0])).or_else(|why| {
            log::debug!("line {i} translated alone ({why})");
            translate_alone(t, pair, &cues[i])
        });
        match got {
            Ok(ok) => out[i - targets.start] = Some(ok),
            Err(why) => log::warn!("line {i} not translated ({why}): {:?}", cues[i]),
        }
    }
    out
}

pub fn translate_line(t: &mut dyn Translator, pair: &LangPair, text: &str) -> Option<String> {
    translate_alone(t, pair, text).ok()
}

fn translate_alone(t: &mut dyn Translator, pair: &LangPair, text: &str) -> Result<String, String> {
    let raw = t.complete(&build_prompt(pair, text), MAX_TOKENS_PER_LINE * 2).map_err(|e| format!("model: {e}"))?;
    let raw = restore_speaker_breaks(text, raw.trim());
    match check_translation(text, &raw, &pair.target) {
        Ok(()) => Ok(raw),
        Err(r) => Err(format!("{r:?}: {raw:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mt::{MtError, Translator};

    /// Answers each numbered line in Bulgarian but, like 4B sometimes does, drops the `<br>`.
    struct DropsBreaks;
    impl Translator for DropsBreaks {
        fn complete(&mut self, prompt: &str, _max_tokens: u32) -> Result<String, MtError> {
            let body = prompt.split("\n\n\n").nth(1).unwrap().split("<end_of_turn>").next().unwrap();
            Ok(body.replace("<br>", " ").replace("Hi.", "Здравей.").replace("Hello.", "Здрасти.").replace("Bye.", "Чао."))
        }
        fn model_id(&self) -> &str {
            "drops-breaks"
        }
    }

    #[test]
    fn two_speaker_cue_keeps_its_line_break() {
        let pair = LangPair { source: "en".into(), target: "bg".into() };
        let cues = vec!["Bye.".to_string(), "- Hi.\n- Hello.".to_string(), "Bye.".to_string()];
        let out = translate_block(&mut DropsBreaks, &pair, &cues, 0..3, 0);
        assert_eq!(out[1].as_deref(), Some("- Здравей.\n- Здрасти."));
    }

    /// Translates every `[n] cN` line of the prompt to `[n] БГ-N`.
    /// `max_lines`: blocks with more lines get only their first line back (forces a mismatch).
    /// `english`: answers in English instead.
    struct Fake { calls: usize, max_lines: usize, english: bool }

    impl Translator for Fake {
        fn complete(&mut self, prompt: &str, _max_tokens: u32) -> Result<String, MtError> {
            self.calls += 1;
            let body = prompt.split("\n\n\n").nth(1).unwrap().split("<end_of_turn>").next().unwrap();
            let lines: Vec<&str> = body.lines().collect();
            let map = |text: &str| if self.english { format!("this is {text} still") } else { text.replace('c', "БГ-") };
            if lines.len() == 1 && !lines[0].starts_with('[') {
                return Ok(map(lines[0]));
            }
            let keep = if lines.len() > self.max_lines { 1 } else { lines.len() };
            Ok(lines[..keep]
                .iter()
                .map(|l| {
                    let (num, text) = l.split_once("] ").unwrap();
                    format!("{num}] {}", map(text))
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        fn model_id(&self) -> &str { "fake" }
    }

    fn cues(n: usize) -> Vec<String> { (0..n).map(|i| format!("c{i}")).collect() }
    fn pair() -> LangPair { LangPair { source: "en".into(), target: "bg".into() } }

    /// Records the prompts and answers every line that is not given yet with "[Име] Ред N".
    struct Records(Vec<String>);
    impl Translator for Records {
        fn complete(&mut self, prompt: &str, _max_tokens: u32) -> Result<String, MtError> {
            self.0.push(prompt.to_string());
            let (user, model) = prompt.split_once("<end_of_turn>").unwrap();
            let lines = user.split("\n\n\n").nth(1).unwrap().lines().count();
            let known = model.lines().filter(|l| l.starts_with('[')).count();
            Ok((known + 1..=lines).map(|n| format!("[{n}] [Име] Ред")).collect::<Vec<_>>().join("\n"))
        }
        fn model_id(&self) -> &str { "records" }
    }

    #[test]
    fn bulgarian_block_goes_on_from_the_lines_before_it() {
        let cues: Vec<String> = ["One.", "Two.", "[Laura] When I was little,", "I was afraid.", "Five."].map(String::from).into();
        let mut t = Records(Vec::new());
        let out = translate_block_after(&mut t, &pair(), &cues, 2..4, 3, &["Две.".to_string()]);
        // Line 1 has no translation yet, so the block starts at line 2, after the tone example.
        assert!(t.0[0].contains("\n\n\n[1] What do you think? You know me.\n[2] Two.\n[3] [Laura] When I was little,\n[4] [Laura] I was afraid.\n[5] Five.<end"), "{}", t.0[0]);
        assert!(t.0[0].ends_with("<start_of_turn>model\n[1] Какво мислиш? Познаваш ме.\n[2] Две.\n"), "{}", t.0[0]);
        // A name in the subtitle itself stays, an added one is taken off again.
        assert_eq!(out, vec![Some("[Име] Ред".to_string()), Some("Ред".to_string())]);
    }

    #[test]
    fn polite_address_nearby_makes_the_tone_polite() {
        let cues: Vec<String> = ["Good evening, ma'am.", "Are you alone?"].map(String::from).into();
        let mut t = Records(Vec::new());
        translate_block(&mut t, &pair(), &cues, 1..2, 3);
        assert!(t.0[0].ends_with("[1] Какво мислите? Познавате ме.\n"), "{}", t.0[0]);
    }

    #[test]
    fn other_languages_get_no_hints() {
        let cues: Vec<String> = ["Yes, sir.", "[Laura] When I was little,", "I was afraid."].map(String::from).into();
        let mut t = Records(Vec::new());
        let ro = LangPair { source: "en".into(), target: "ro".into() };
        translate_block_after(&mut t, &ro, &cues, 2..3, 3, &["x".to_string()]);
        assert_eq!(t.0[0], build_prompt(&ro, &number_block(&cues)));
    }

    #[test]
    fn keeps_only_targets() {
        let mut t = Fake { calls: 0, max_lines: 100, english: false };
        let out = translate_block(&mut t, &pair(), &cues(10), 3..5, 3);
        assert_eq!(out, vec![Some("БГ-3".to_string()), Some("БГ-4".to_string())]);
        assert_eq!(t.calls, 1);
    }

    #[test]
    fn mismatch_falls_back_per_line() {
        // With the tone example, the main window 0..8 has 9 lines (fails); the per-line retry
        // windows have at most 8 (succeed).
        let mut t = Fake { calls: 0, max_lines: 8, english: false };
        let out = translate_block(&mut t, &pair(), &cues(10), 3..5, 3);
        assert_eq!(out, vec![Some("БГ-3".to_string()), Some("БГ-4".to_string())]);
        assert_eq!(t.calls, 1 + 2);
    }

    #[test]
    fn line_alone_when_every_window_merges_lines() {
        // A sentence split over several cues: the model joins them, so every numbered window comes
        // back a line short. Without its neighbours each line translates.
        let mut t = Fake { calls: 0, max_lines: 1, english: false };
        let out = translate_block(&mut t, &pair(), &cues(10), 3..5, 3);
        assert_eq!(out, vec![Some("БГ-3".to_string()), Some("БГ-4".to_string())]);
        assert_eq!(t.calls, 1 + 2 + 2, "block, then each line in its window, then each line alone");
    }

    #[test]
    fn rejected_line_becomes_none_after_retry() {
        let mut t = Fake { calls: 0, max_lines: 100, english: true };
        let out = translate_block(&mut t, &pair(), &cues(10), 3..5, 3);
        assert_eq!(out, vec![None, None]);
        assert_eq!(t.calls, 1 + 2 + 2);
    }

    #[test]
    fn window_clamps_at_edges() {
        let mut t = Fake { calls: 0, max_lines: 100, english: false };
        let out = translate_block(&mut t, &pair(), &cues(3), 0..3, 3);
        assert_eq!(out.len(), 3);
        assert!(out.iter().all(Option::is_some));
    }

    #[test]
    fn single_line_validated() {
        let mut t = Fake { calls: 0, max_lines: 100, english: false };
        assert_eq!(translate_line(&mut t, &pair(), "c7"), Some("БГ-7".to_string()));
        let mut e = Fake { calls: 0, max_lines: 100, english: true };
        assert_eq!(translate_line(&mut e, &pair(), "c7 now"), None);
    }
}
