//! Needs a real model: `SUBTRANS_MODEL=<gguf> cargo test --release -p subtrans --test llama_smoke -- --ignored`
use subtrans::mt::{LangPair, Translator, llama::LlamaTranslator, translate_line};

#[test]
#[ignore]
fn translates_one_line_to_bulgarian() {
    let path = std::env::var("SUBTRANS_MODEL").expect("set SUBTRANS_MODEL to a TranslateGemma GGUF");
    let mut t = LlamaTranslator::load(std::path::Path::new(&path), "tg4b-q4km").unwrap();
    assert_eq!(t.model_id(), "tg4b-q4km");
    let pair = LangPair { source: "en".into(), target: "bg".into() };
    let started = std::time::Instant::now();
    let out = translate_line(&mut t, &pair, "You're a jerk, Thom.").expect("valid translation");
    eprintln!("translation: {out:?} in {:?}", started.elapsed());
    assert!(out.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)), "not Cyrillic: {out}");
    assert!(!out.to_lowercase().contains("professional"));
}
