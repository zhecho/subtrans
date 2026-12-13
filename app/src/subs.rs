//! Subtitle file parsing: Netflix TTML/DFXP (tick or clock timing), WebVTT and SRT.
//! Output is plain text cues; styling and markup are stripped, line breaks are kept as `\n`.

use quick_xml::Reader;
use quick_xml::events::Event;

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubFormat {
    WebVtt,
    Ttml,
    Srt,
}

#[derive(Debug, thiserror::Error)]
pub enum SubsError {
    #[error("malformed XML: {0}")]
    Xml(String),
    #[error("bad timestamp: {0}")]
    Time(String),
}

/// Map a Netflix timed-text downloadable key to a parser.
pub fn format_from_netflix(key: &str) -> Option<SubFormat> {
    match key {
        "webvtt-lssdh-ios8" => Some(SubFormat::WebVtt),
        "dfxp-ls-sdh" | "simplesdh" | "imsc1.1" => Some(SubFormat::Ttml),
        _ => None,
    }
}

pub fn parse(format: SubFormat, body: &str) -> Result<Vec<Cue>, SubsError> {
    let mut cues = match format {
        SubFormat::Ttml => parse_ttml(body)?,
        SubFormat::WebVtt | SubFormat::Srt => parse_line_based(body)?,
    };
    cues.retain(|c| !c.text.is_empty());
    cues.sort_by_key(|c| c.start_ms);
    Ok(cues)
}

const DEFAULT_TICK_RATE: f64 = 10_000_000.0;

fn parse_ttml(body: &str) -> Result<Vec<Cue>, SubsError> {
    let mut reader = Reader::from_str(body);
    let mut tick_rate = DEFAULT_TICK_RATE;
    let mut cues = Vec::new();
    // (start, end, text) of the <p> being read
    let mut current: Option<(u64, u64, String)> = None;
    let xml_err = |e: &dyn std::fmt::Display| SubsError::Xml(e.to_string());

    loop {
        match reader.read_event().map_err(|e| xml_err(&e))? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "tt" => {
                for a in e.attributes().flatten() {
                    if a.key.local_name().as_ref() == "tickRate" {
                        let v = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map_err(|e| xml_err(&e))?;
                        tick_rate = v.trim().parse().map_err(|_| SubsError::Time(v.to_string()))?;
                    }
                }
            }
            Event::Start(e) if e.local_name().as_ref() == "p" => {
                let (mut begin, mut end) = (None, None);
                for a in e.attributes().flatten() {
                    let v = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map_err(|e| xml_err(&e))?.to_string();
                    match a.key.local_name().as_ref() {
                        "begin" => begin = Some(ttml_time(&v, tick_rate)?),
                        "end" => end = Some(ttml_time(&v, tick_rate)?),
                        _ => {}
                    }
                }
                if let (Some(b), Some(e)) = (begin, end) {
                    current = Some((b, e, String::new()));
                }
            }
            Event::Empty(e) if e.local_name().as_ref() == "br" => {
                if let Some((_, _, text)) = current.as_mut() {
                    text.push('\n');
                }
            }
            Event::Text(t) => {
                if let Some((_, _, text)) = current.as_mut() {
                    text.push_str(&t.xml10_content());
                }
            }
            Event::GeneralRef(r) => {
                if let Some((_, _, text)) = current.as_mut() {
                    if let Some(c) = r.resolve_char_ref().map_err(|e| xml_err(&e))? {
                        text.push(c);
                    } else {
                        let name: &str = r.as_ref();
                        text.push_str(named_entity(name).unwrap_or(""));
                    }
                }
            }
            Event::End(e) if e.local_name().as_ref() == "p" => {
                if let Some((start_ms, end_ms, text)) = current.take() {
                    cues.push(Cue { start_ms, end_ms, text: tidy(&text) });
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(cues)
}

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    })
}

/// TTML time expressions: `<n>t` ticks, `<n>s`, `<n>ms`, or clock `hh:mm:ss(.fff)`.
fn ttml_time(v: &str, tick_rate: f64) -> Result<u64, SubsError> {
    let v = v.trim();
    let bad = || SubsError::Time(v.to_string());
    if let Some(n) = v.strip_suffix("ms") {
        return n.parse::<f64>().map(|x| x.round() as u64).map_err(|_| bad());
    }
    if let Some(n) = v.strip_suffix('t') {
        let ticks: f64 = n.parse().map_err(|_| bad())?;
        return Ok((ticks / tick_rate * 1000.0).round() as u64);
    }
    if let Some(n) = v.strip_suffix('s') {
        return n.parse::<f64>().map(|x| (x * 1000.0).round() as u64).map_err(|_| bad());
    }
    clock_time(v).ok_or_else(bad)
}

/// `hh:mm:ss.fff`, `mm:ss.fff`, with `.` or `,` before the fraction.
fn clock_time(v: &str) -> Option<u64> {
    let v = v.trim().replace(',', ".");
    let parts: Vec<&str> = v.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [h, m, s] => (h.parse::<u64>().ok()?, m.parse::<u64>().ok()?, *s),
        [m, s] => (0, m.parse::<u64>().ok()?, *s),
        _ => return None,
    };
    let secs: f64 = s.parse().ok()?;
    Some(h * 3_600_000 + m * 60_000 + (secs * 1000.0).round() as u64)
}

/// WebVTT and SRT: blocks separated by blank lines, a `-->` timing line, then text lines.
fn parse_line_based(body: &str) -> Result<Vec<Cue>, SubsError> {
    let body = body.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in body.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some(timing) = lines.next() else { continue };
        let mut it = timing.split("-->");
        let start = it.next().unwrap_or("");
        // cue settings (e.g. `line:90%`) follow the end time after whitespace
        let end = it.next().unwrap_or("").split_whitespace().next().unwrap_or("");
        let start_ms = clock_time(start).ok_or_else(|| SubsError::Time(timing.to_string()))?;
        let end_ms = clock_time(end).ok_or_else(|| SubsError::Time(timing.to_string()))?;
        let text: Vec<String> = lines.map(strip_tags).collect();
        cues.push(Cue { start_ms, end_ms, text: tidy(&text.join("\n")) });
    }
    Ok(cues)
}

fn strip_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_tag = false;
    for c in line.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&lrm;", "")
        .replace("&rlm;", "")
        .replace("&amp;", "&")
}

/// Collapse whitespace inside each line, drop empty lines.
fn tidy(text: &str) -> String {
    text.split('\n')
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
