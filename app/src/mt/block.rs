//! Translate dialogue in numbered blocks with surrounding context; validate and retry per line.

use super::Translator;
use super::prompt::{LangPair, build_prompt, check_translation, number_block, parse_numbered, restore_speaker_breaks};
use std::ops::Range;

/// Generation budget per subtitle line (Bulgarian subtitle lines are well under this).
const MAX_TOKENS_PER_LINE: u32 = 96;

fn window(len: usize, targets: &Range<usize>, context: usize) -> Range<usize> {
    targets.start.saturating_sub(context)..(targets.end + context).min(len)
}

/// Translate `lines` as one numbered block; `None` if the model fails or the count is wrong.
fn run_block(t: &mut dyn Translator, pair: &LangPair, lines: &[String]) -> Option<Vec<String>> {
    let prompt = build_prompt(pair, &number_block(lines));
    let raw = t.complete(&prompt, MAX_TOKENS_PER_LINE * lines.len() as u32).ok()?;
    parse_numbered(&raw, lines.len()).ok()
}

pub fn translate_block(
    t: &mut dyn Translator,
    pair: &LangPair,
    cues: &[String],
    targets: Range<usize>,
    context: usize,
) -> Vec<Option<String>> {
    let targets = targets.start.min(cues.len())..targets.end.min(cues.len());
    let mut out: Vec<Option<String>> = vec![None; targets.len()];
    let win = window(cues.len(), &targets, context);
    let accept = |i: usize, got: &str| {
        let got = restore_speaker_breaks(&cues[i], got);
        check_translation(&cues[i], &got, &pair.target).is_ok().then_some(got)
    };

    let mut retry = Vec::new();
    match run_block(t, pair, &cues[win.clone()]) {
        Some(parsed) => {
            for i in targets.clone() {
                match accept(i, &parsed[i - win.start]) {
                    Some(ok) => out[i - targets.start] = Some(ok),
                    None => retry.push(i),
                }
            }
        }
        None => retry.extend(targets.clone()),
    }
    for i in retry {
        let w = window(cues.len(), &(i..i + 1), context);
        if let Some(parsed) = run_block(t, pair, &cues[w.clone()]) {
            out[i - targets.start] = accept(i, &parsed[i - w.start]);
        }
    }
    out
}

pub fn translate_line(t: &mut dyn Translator, pair: &LangPair, text: &str) -> Option<String> {
    let raw = t.complete(&build_prompt(pair, text), MAX_TOKENS_PER_LINE * 2).ok()?;
    let raw = raw.trim();
    let raw = restore_speaker_breaks(text, raw);
    check_translation(text, &raw, &pair.target).is_ok().then_some(raw)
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

    #[test]
    fn keeps_only_targets() {
        let mut t = Fake { calls: 0, max_lines: 100, english: false };
        let out = translate_block(&mut t, &pair(), &cues(10), 3..5, 3);
        assert_eq!(out, vec![Some("БГ-3".to_string()), Some("БГ-4".to_string())]);
        assert_eq!(t.calls, 1);
    }

    #[test]
    fn mismatch_falls_back_per_line() {
        // Main window 0..8 has 8 lines (fails); per-line retry windows have 7 lines (succeed).
        let mut t = Fake { calls: 0, max_lines: 7, english: false };
        let out = translate_block(&mut t, &pair(), &cues(10), 3..5, 3);
        assert_eq!(out, vec![Some("БГ-3".to_string()), Some("БГ-4".to_string())]);
        assert_eq!(t.calls, 1 + 2);
    }

    #[test]
    fn rejected_line_becomes_none_after_retry() {
        let mut t = Fake { calls: 0, max_lines: 100, english: true };
        let out = translate_block(&mut t, &pair(), &cues(10), 3..5, 3);
        assert_eq!(out, vec![None, None]);
        assert_eq!(t.calls, 1 + 2);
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
