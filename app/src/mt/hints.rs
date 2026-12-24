//! Hints for a Bulgarian translation, whose words show what English does not: whether "you" is an
//! informal "ти" or a polite "вие", and whether the speaker is a man or a woman.
//!
//! TranslateGemma ignores instructions about either, but it follows examples closely. So the tone
//! is set by an example line in front of every block, and the gender by the speaker's name in
//! brackets, repeated where a sentence of that speaker goes on in the next cue.

/// Is `target` a language these hints are written and tested for?
pub fn supported(target: &str) -> bool {
    target == "bg"
}

/// An English line and its translation that set the tone of what follows.
pub fn tone_example(polite: bool) -> (&'static str, &'static str) {
    if polite { ("What do you think? You know me.", "Какво мислите? Познавате ме.") } else { ("What do you think? You know me.", "Какво мислиш? Познаваш ме.") }
}

const TITLES: &[&str] = &[
    "sir", "ma'am", "madam", "miss", "officer", "detective", "inspector", "doctor", "professor", "your honor", "your honour",
    "your majesty", "your highness", "your grace",
];
/// Titles that come with a name: "Mr. Reed", "Officer Reed".
const BEFORE_NAME: &[&str] = &["mr", "mrs", "ms", "dr", "miss", "officer", "detective", "inspector", "doctor", "professor"];

/// Does someone address another person politely in this English line: "Yes, sir.", "Officer?",
/// "Thank you, Mr. Reed."? Talking about them ("Mr. Reed is here.") does not count.
pub fn polite_address(text: &str) -> bool {
    let mut plain = String::new();
    let mut depth = 0u32;
    for c in text.to_lowercase().replace('’', "'").chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    for t in ["mr", "mrs", "ms", "dr"] {
        plain = plain.replace(&format!("{t}. "), &format!("{t} "));
    }
    plain.split([',', '.', '?', '!', ';', ':', '…', '—', '–', '"', '\n']).any(|part| {
        let part = part.trim_matches(|c: char| !c.is_alphanumeric());
        let words: Vec<&str> = part.split_whitespace().collect();
        TITLES.contains(&part)
            || matches!(words[..], [title, name] if BEFORE_NAME.contains(&title) && !matches!(name, "me" | "you" | "him" | "her" | "it" | "us" | "them"))
            // "Yes sir", "Thank you ma'am"
            || (words.len() <= 3 && matches!(words.last(), Some(&"sir" | &"ma'am")) && !matches!(words[0], "the" | "a" | "this" | "that"))
    })
}

fn has_speaker_dash(text: &str) -> bool {
    text.lines().any(|l| l.trim_start().starts_with(['-', '–', '—']))
}

/// The speaker a cue starts with: "[Laura] I'm here." gives "Laura". Sounds are written in small
/// letters ("[sighs]") and are not speakers, except words for a person.
fn speaker(text: &str) -> Option<&str> {
    let (label, rest) = text.trim_start().strip_prefix('[')?.split_once(']')?;
    let name = label.split(',').next()?.trim();
    let person = ["man", "woman", "boy", "girl"].iter().any(|p| name.split_whitespace().next() == Some(p));
    (!rest.trim().is_empty() && (person || name.starts_with(char::is_uppercase))).then_some(name)
}

/// Does the sentence of `prev` clearly go on in `next`?
fn goes_on(prev: &str, next: &str) -> bool {
    let (prev, next) = (prev.trim_end(), next.trim_start());
    if has_speaker_dash(prev) || has_speaker_dash(next) || next.starts_with('[') {
        return false;
    }
    let small = next.trim_start_matches(['.', '…', ' ']).starts_with(char::is_lowercase);
    let i = next.split(|c: char| !c.is_alphanumeric()).next() == Some("I");
    prev.ends_with(',')
        || (prev.ends_with(char::is_alphanumeric) && (small || i))
        || ((prev.ends_with("...") || prev.ends_with('…')) && small)
}

/// The speaker of cue `i` when only an earlier cue names them and their sentence goes on in it.
pub fn carried_speaker(cues: &[String], i: usize) -> Option<&str> {
    for back in 1..=3.min(i) {
        let prev = &cues[i - back];
        if !goes_on(prev, &cues[i - back + 1]) {
            return None;
        }
        if let Some(name) = speaker(prev) {
            return Some(name);
        }
    }
    None
}

/// Take the bracketed name that was added to a line off its translation again, and a comma that
/// belongs to the end of the cue before it.
pub fn drop_label(text: &str) -> &str {
    let text = text.trim_start();
    let text = text.strip_prefix('[').and_then(|t| t.split_once(']')).map_or(text, |(_, rest)| rest);
    text.trim_start_matches([',', ' '])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polite_address_is_spoken_to_not_about() {
        for yes in ["Yes, sir.", "Yes sir!", "Ma'am, step back.", "Thank you, Mr. Reed.", "Officer?", "- Hi.\n- Good evening, doctor.", "No, Your Honor.", "Ma’am?"] {
            assert!(polite_address(yes), "{yes}");
        }
        for no in ["Mr. Reed is here.", "I called the doctor.", "[Officer Reed] Get in.", "Are you ready?", "Miss me?", "The officer lied.", "I miss you."] {
            assert!(!polite_address(no), "{no}");
        }
    }

    fn cues(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn speaker_is_carried_only_within_a_sentence() {
        let c = cues(&["[Laura] When I was little,", "I was afraid", "of the dark.", "Really?"]);
        assert_eq!((0..4).map(|i| carried_speaker(&c, i)).collect::<Vec<_>>(), [None, Some("Laura"), Some("Laura"), None]);
        assert_eq!(carried_speaker(&cues(&["[woman, in French] I thought...", "...it was over."]), 1), Some("woman"));
        for other in [
            ["[Laura] I'm tired.", "Go to bed."],          // the sentence ended
            ["[sighs] I thought", "it was over."],         // a sound, not a speaker
            ["- [Laura] Wait,\n- What?", "come here."],    // two speakers
            ["[Laura] Wait,", "- No.\n- Yes."],
            ["[Laura] Wait,", "[James] what is it?"],      // names its own speaker
            ["[Laura]", "come here."],                     // a name with nothing said
        ] {
            assert_eq!(carried_speaker(&cues(&other), 1), None, "{other:?}");
        }
    }

    #[test]
    fn label_is_dropped() {
        assert_eq!(drop_label("[Лора] Бях уморена."), "Бях уморена.");
        assert_eq!(drop_label("[Лора] , че забравих."), "че забравих.");
        assert_eq!(drop_label("Бях уморена."), "Бях уморена.");
    }
}
