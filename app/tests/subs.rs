use subtrans::subs::{SubFormat, format_from_netflix, parse};

const TTML_CLOCK: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
<p begin="00:01:02.500" end="00:01:04.000">Clock time</p>
</div></body></tt>"#;

#[test]
fn ttml_ticks_br_spans_entities() {
    let cues = parse(SubFormat::Ttml, include_str!("fixtures/netflix_sample.ttml")).unwrap();
    assert_eq!(cues[0].start_ms, 1_234_567);
    assert_eq!(cues[0].end_ms, 1_237_567);
    assert_eq!(cues[0].text, "- Hi.\n- Hello & bye.");
    assert_eq!(cues[1].text, "He said never again.");
    assert!(cues.iter().all(|c| !c.text.contains('<')));
    assert_eq!(cues.len(), 2, "whitespace-only cue must be dropped");
}

#[test]
fn ttml_clock_time_format() {
    let cues = parse(SubFormat::Ttml, TTML_CLOCK).unwrap();
    assert_eq!((cues[0].start_ms, cues[0].end_ms), (62_500, 64_000));
    assert_eq!(cues[0].text, "Clock time");
}

#[test]
fn webvtt_strips_tags_and_settings() {
    let cues = parse(SubFormat::WebVtt, include_str!("fixtures/sample.vtt")).unwrap();
    assert_eq!(cues.len(), 2);
    assert_eq!((cues[0].start_ms, cues[0].end_ms, cues[0].text.as_str()), (1_000, 2_000, "Hey"));
    assert_eq!(cues[1].text, "First line\nSecond & last");
}

#[test]
fn srt_tears_of_steel_first_cue() {
    let cues = parse(SubFormat::Srt, include_str!("fixtures/tos-en.srt")).unwrap();
    assert_eq!(
        (cues[0].start_ms, cues[0].end_ms, cues[0].text.as_str()),
        (23_000, 24_500, "You're a jerk, Thom.")
    );
    assert_eq!(cues.len(), 76);
    assert!(cues.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
}

#[test]
fn netflix_format_keys() {
    assert_eq!(format_from_netflix("imsc1.1"), Some(SubFormat::Ttml));
    assert_eq!(format_from_netflix("dfxp-ls-sdh"), Some(SubFormat::Ttml));
    assert_eq!(format_from_netflix("simplesdh"), Some(SubFormat::Ttml));
    assert_eq!(format_from_netflix("webvtt-lssdh-ios8"), Some(SubFormat::WebVtt));
    assert_eq!(format_from_netflix("nflx-cmisc"), None);
}
