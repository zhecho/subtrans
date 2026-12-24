//! TranslateGemma prompt (exact copy of the model's chat template), numbered dialogue blocks,
//! and validation of what the model returns.

/// Part of the translation cache key: raise it when the prompt or block format changes for `target`.
pub fn prompt_version(target: &str) -> u32 {
    if super::hints::supported(target) { 3 } else { 2 }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LangPair {
    pub source: String,
    pub target: String,
}

const LANGS: &[(&str, &str)] = &[
    ("en", "English"), ("bg", "Bulgarian"), ("de", "German"), ("fr", "French"), ("es", "Spanish"),
    ("it", "Italian"), ("ru", "Russian"), ("uk", "Ukrainian"), ("pl", "Polish"), ("pt", "Portuguese"),
    ("pt-BR", "Portuguese"), ("nl", "Dutch"), ("ja", "Japanese"), ("ko", "Korean"), ("zh", "Chinese"),
    ("el", "Greek"), ("tr", "Turkish"), ("ro", "Romanian"), ("cs", "Czech"), ("sv", "Swedish"),
];

/// Region variants TranslateGemma names explicitly; every other code is reduced to its base subtag.
const KEEP_REGION: &[&str] = &["pt-BR"];

pub fn lang_name(code: &str) -> Option<&'static str> {
    LANGS.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

/// Netflix language code → TranslateGemma code (`en-US` → `en`, `zh-Hans` → `zh`, `pt-BR` kept).
pub fn normalize_lang(code: &str) -> String {
    let code = code.trim().replace('_', "-");
    if let Some(keep) = KEEP_REGION.iter().find(|k| k.eq_ignore_ascii_case(&code)) {
        return keep.to_string();
    }
    code.split('-').next().unwrap_or("").to_ascii_lowercase()
}

pub fn build_prompt(pair: &LangPair, text: &str) -> String {
    let (s, t) = (pair.source.as_str(), pair.target.as_str());
    let sn = lang_name(s).unwrap_or(s);
    let tn = lang_name(t).unwrap_or(t);
    format!(
        "<start_of_turn>user\nYou are a professional {sn} ({s}) to {tn} ({t}) translator. \
Your goal is to accurately convey the meaning and nuances of the original {sn} text while adhering to \
{tn} grammar, vocabulary, and cultural sensitivities.\nProduce only the {tn} translation, without any \
additional explanations or commentary. Please translate the following {sn} text into {tn}:\n\n\n\
{}<end_of_turn>\n<start_of_turn>model\n",
        text.trim()
    )
}

const BR: &str = " <br> ";

pub fn number_block(lines: &[String]) -> String {
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| format!("[{}] {}", i + 1, l.trim().replace('\n', BR)))
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockError {
    CountMismatch { got: usize, expected: usize },
}

/// Lines that do not start with `[n]` are ignored (blank lines, model commentary).
pub fn parse_numbered(output: &str, expected: usize) -> Result<Vec<String>, BlockError> {
    let mut found: Vec<(usize, String)> = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some((num, text)) = rest.split_once(']') else { continue };
        let Ok(n) = num.trim().parse::<usize>() else { continue };
        if found.iter().all(|(m, _)| *m != n) {
            found.push((n, text.trim().to_string()));
        }
    }
    let in_range = found.iter().all(|(n, _)| (1..=expected).contains(n));
    if found.len() != expected || !in_range {
        return Err(BlockError::CountMismatch { got: found.len(), expected });
    }
    found.sort_by_key(|(n, _)| *n);
    Ok(found.into_iter().map(|(_, t)| unbreak(&t)).collect())
}

/// A two-speaker cue (every source line starts with a dash) whose translation came back on one
/// line is split again before each dash, so the speakers stay on separate lines.
pub fn restore_speaker_breaks(source: &str, out: &str) -> String {
    const DASHES: [char; 3] = ['-', '–', '—'];
    let speakers = source.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>();
    let two_speaker = speakers.len() >= 2 && speakers.iter().all(|l| l.trim_start().starts_with(DASHES));
    let out = out.trim();
    if !two_speaker || out.lines().count() >= speakers.len() || !out.starts_with(DASHES) {
        return out.to_string();
    }
    // Split before every dash that follows whitespace (a new speaker), keep it only if it gives
    // exactly one line per speaker.
    let mut parts = vec![String::new()];
    let mut prev_space = false;
    for c in out.chars() {
        if DASHES.contains(&c) && prev_space {
            parts.push(String::new());
        }
        parts.last_mut().unwrap().push(c);
        prev_space = c.is_whitespace();
    }
    let parts: Vec<String> = parts.iter().map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    if parts.len() == speakers.len() { parts.join("\n") } else { out.to_string() }
}

fn unbreak(text: &str) -> String {
    text.replace("<br>", "\n").lines().map(str::trim).collect::<Vec<_>>().join("\n")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Empty,
    SameAsSource,
    WrongScript,
    /// A word half in Cyrillic and half in Latin letters.
    MixedWord,
    PromptLeak,
}

const CYRILLIC_TARGETS: &[&str] = &["bg", "ru", "uk", "mk", "be", "sr"];

pub fn check_translation(source: &str, out: &str, target: &str) -> Result<(), Reject> {
    let out = out.trim();
    if out.is_empty() {
        return Err(Reject::Empty);
    }
    let lower = out.to_lowercase();
    if (lower.contains("professional") && lower.contains("translator")) || lower.contains("<start_of_turn>")
        || lower.contains("<end_of_turn>")
    {
        return Err(Reject::PromptLeak);
    }
    if CYRILLIC_TARGETS.contains(&target) {
        let letters = out.chars().filter(|c| c.is_alphabetic()).count();
        let cyr = out.chars().filter(|c| ('\u{0400}'..='\u{04FF}').contains(c)).count();
        if letters > 0 && cyr * 2 < letters {
            return Err(Reject::WrongScript);
        }
        let mixed = |w: &str| {
            w.chars().any(|c| c.is_ascii_alphabetic()) && w.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
        };
        if out.split(|c: char| !c.is_alphabetic()).any(mixed) {
            return Err(Reject::MixedWord);
        }
    }
    let norm = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
    };
    let (src, dst) = (norm(source), norm(out));
    // A copied multi-word sentence is untranslated; a single word (often a name) may legitimately stay.
    if src.len() >= 2 && src == dst {
        return Err(Reject::SameAsSource);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_speaker_break_is_restored_when_the_model_drops_it() {
        assert_eq!(restore_speaker_breaks("- Hi.\n- Hello.", "– Здравей. – Здрасти."), "– Здравей.\n– Здрасти.");
        assert_eq!(restore_speaker_breaks("-Hi.\n-Hello.", "-Здравей. -Здрасти."), "-Здравей.\n-Здрасти.");
        // Already two lines, or not a two-speaker cue, or nothing to split on: unchanged.
        assert_eq!(restore_speaker_breaks("- Hi.\n- Hello.", "- Здравей.\n- Здрасти."), "- Здравей.\n- Здрасти.");
        assert_eq!(restore_speaker_breaks("Wait - what?", "Чакай - какво?"), "Чакай - какво?");
        assert_eq!(restore_speaker_breaks("- Hi.\n- Hello.", "Здравейте и на двамата."), "Здравейте и на двамата.");
    }

    use super::*;

    fn en_bg() -> LangPair {
        LangPair { source: "en".into(), target: "bg".into() }
    }

    #[test]
    fn prompt_matches_template_en_bg() {
        let expected = "<start_of_turn>user\nYou are a professional English (en) to Bulgarian (bg) translator. Your goal is to accurately convey the meaning and nuances of the original English text while adhering to Bulgarian grammar, vocabulary, and cultural sensitivities.\nProduce only the Bulgarian translation, without any additional explanations or commentary. Please translate the following English text into Bulgarian:\n\n\nHi.<end_of_turn>\n<start_of_turn>model\n";
        assert_eq!(build_prompt(&en_bg(), "  Hi.  "), expected);
    }

    #[test]
    fn numbered_roundtrip_with_two_speakers() {
        assert_eq!(
            number_block(&["- Hi.\n- Hello.".into(), "Bye.".into()]),
            "[1] - Hi. <br> - Hello.\n[2] Bye."
        );
        assert_eq!(
            parse_numbered("[1] - Здрасти. <br> - Здравей.\n[2] Чао.", 2).unwrap(),
            vec!["- Здрасти.\n- Здравей.".to_string(), "Чао.".to_string()]
        );
        assert_eq!(parse_numbered("[1] А<br>Б", 1).unwrap(), vec!["А\nБ".to_string()]);
    }

    #[test]
    fn parse_tolerates_blank_lines_and_trailing_text_after_last_number() {
        assert_eq!(
            parse_numbered("\n[1] Едно\n\n[2] Две\nNote: that was easy", 2).unwrap(),
            vec!["Едно".to_string(), "Две".to_string()]
        );
    }

    #[test]
    fn count_mismatch_is_error() {
        assert_eq!(
            parse_numbered("[1] a\n[2] b\n[3] c", 2),
            Err(BlockError::CountMismatch { got: 3, expected: 2 })
        );
        assert_eq!(parse_numbered("[1] a", 2), Err(BlockError::CountMismatch { got: 1, expected: 2 }));
    }

    #[test]
    fn rejects_untranslated_copy() {
        assert!(check_translation("That's nice.", "That's nice.", "bg").is_err());
        assert_eq!(
            check_translation("We have to go now.", "We have to go now.", "de"),
            Err(Reject::SameAsSource)
        );
        assert_eq!(check_translation("Hi.", "  ", "bg"), Err(Reject::Empty));
    }

    #[test]
    fn rejects_word_in_two_scripts() {
        assert_eq!(check_translation("I'm glad you came.", "Радвам се, че дойдоste.", "bg"), Err(Reject::MixedWord));
        assert_eq!(check_translation("Your iPhone and the USB cable.", "Твоят iPhone и USB-кабелът.", "bg"), Ok(()));
    }

    #[test]
    fn rejects_prompt_leak() {
        let leaked = "You are a professional English (en-GB) to English (en-GB) translator. Your goal is to accurately convey the meaning and nuances of the original English text while adhering to English grammar, vocabulary, and cultural sensitivities.\nProduce only the English translation, without any additional explanations or commentary. Please translate the following English text into English:\n\nThom.";
        assert_eq!(check_translation("Thom.", leaked, "bg"), Err(Reject::PromptLeak));
    }

    #[test]
    fn accepts_name_only_line() {
        assert_eq!(check_translation("Thom.", "Том.", "bg"), Ok(()));
        assert_eq!(check_translation("Barley!", "Barley!", "de"), Ok(()));
        assert_eq!(check_translation("...", "...", "bg"), Ok(()));
    }

    #[test]
    fn normalize_codes() {
        assert_eq!(normalize_lang("en-US"), "en");
        assert_eq!(normalize_lang("zh-Hans"), "zh");
        assert_eq!(normalize_lang("pt-BR"), "pt-BR");
        assert_eq!(normalize_lang("BG"), "bg");
        assert_eq!(lang_name("bg"), Some("Bulgarian"));
        assert_eq!(lang_name("pt-BR"), Some("Portuguese"));
        assert_eq!(lang_name("xx"), None);
    }
}
