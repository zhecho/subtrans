//! Speed and quality gate for the translator (spec §9.1). Replaces the Python bake-off.
//!
//! `mt-eval [--model 4b|12b] [--cues 40] [--out <md>]`
//! Runs the first N Tears of Steel cues through three modes, prints seconds per line against the
//! gate and exits 1 if a gated mode is too slow. Writes a side-by-side markdown table for a human read.

use std::time::Instant;
use subtrans::models::{ModelChoice, ensure_model};
use subtrans::mt::llama::LlamaTranslator;
use subtrans::mt::{LangPair, Translator, translate_block, translate_block_after, translate_line};
use subtrans::subs::{SubFormat, parse};

const CUES: &str = include_str!("../../tests/fixtures/tos-en.srt");
const BLOCK: usize = 8;
const CONTEXT: usize = 3;

struct Mode {
    name: &'static str,
    gate_s: Option<f64>,
    out: Vec<Option<String>>,
    secs_per_line: f64,
}

fn gates(model: ModelChoice) -> [(&'static str, Option<f64>); 3] {
    match model {
        // Spike baselines (llama-server, same quant): 0.72 s and 2.59 s, +10 %.
        ModelChoice::Gemma4B => [("line", Some(0.792)), ("ctx3", Some(2.849)), ("block8", Some(2.59))],
        // 12B spike baseline for ctx3: 7.97 s, +10 %.
        ModelChoice::Gemma12B => [("line", None), ("ctx3", Some(8.767)), ("block8", None)],
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let model = match arg("--model").as_deref().unwrap_or("4b") {
        "4b" => ModelChoice::Gemma4B,
        "12b" => ModelChoice::Gemma12B,
        other => panic!("unknown --model {other} (use 4b or 12b)"),
    };
    let n: usize = arg("--cues").map(|v| v.parse().expect("--cues number")).unwrap_or(40);
    let out_path = arg("--out").unwrap_or_else(|| format!("target/mt-eval-{}.md", model.spec().id));

    let cues: Vec<String> = parse(SubFormat::Srt, CUES).expect("fixture parses").into_iter().take(n).map(|c| c.text).collect();
    let pair = LangPair { source: "en".into(), target: "bg".into() };

    let path = ensure_model(model, |done, total| {
        if total > 0 && done % (256 << 20) < (1 << 20) {
            eprintln!("downloading {:.0}%", done as f64 * 100.0 / total as f64);
        }
    })
    .expect("model available");
    let t0 = Instant::now();
    let mut t = LlamaTranslator::load(&path, model.spec().id).expect("model loads");
    let load_s = t0.elapsed().as_secs_f64();
    // Warm-up: Metal compiles its kernels on first use; not part of the per-line numbers.
    let _ = translate_line(&mut t, &pair, "Hello.");

    let [line_gate, ctx_gate, block_gate] = gates(model);
    let mut modes = Vec::new();

    let started = Instant::now();
    let out: Vec<_> = cues.iter().map(|c| translate_line(&mut t, &pair, c)).collect();
    modes.push(Mode { name: line_gate.0, gate_s: line_gate.1, out, secs_per_line: started.elapsed().as_secs_f64() / n as f64 });

    let started = Instant::now();
    let out: Vec<_> = (0..cues.len()).map(|i| translate_block(&mut t, &pair, &cues, i..i + 1, CONTEXT).remove(0)).collect();
    modes.push(Mode { name: ctx_gate.0, gate_s: ctx_gate.1, out, secs_per_line: started.elapsed().as_secs_f64() / n as f64 });

    let started = Instant::now();
    let mut out = Vec::new();
    for start in (0..cues.len()).step_by(BLOCK) {
        // Like the app: each block sees how the lines before it were translated.
        let before: Vec<String> = out.iter().rev().map_while(|o: &Option<String>| o.clone()).take(CONTEXT).collect();
        let before: Vec<String> = before.into_iter().rev().collect();
        out.extend(translate_block_after(&mut t, &pair, &cues, start..(start + BLOCK).min(cues.len()), CONTEXT, &before));
    }
    modes.push(Mode { name: block_gate.0, gate_s: block_gate.1, out, secs_per_line: started.elapsed().as_secs_f64() / n as f64 });

    println!("\nmodel {} · {n} cues · load {load_s:.1}s (not counted)", t.model_id());
    println!("{:<8} {:>10} {:>10} {:>10} {:>6}", "mode", "s/line", "gate", "rejected", "");
    let mut failed = false;
    for m in &modes {
        let rejected = m.out.iter().filter(|o| o.is_none()).count();
        let verdict = match m.gate_s {
            Some(g) if m.secs_per_line <= g => "PASS",
            Some(_) => {
                failed = true;
                "FAIL"
            }
            None => "info",
        };
        let gate = m.gate_s.map(|g| format!("{g:.3}")).unwrap_or_else(|| "-".into());
        println!("{:<8} {:>10.3} {:>10} {:>10} {:>6}", m.name, m.secs_per_line, gate, rejected, verdict);
    }

    let mut md = format!(
        "# mt-eval: {} on Tears of Steel (first {n} cues), EN→BG\n\nLoad {load_s:.1}s (not counted). Seconds per line: {}\n\n| # | English | line | ctx3 | block8 |\n|---|---|---|---|---|\n",
        t.model_id(),
        modes.iter().map(|m| format!("{} {:.2}", m.name, m.secs_per_line)).collect::<Vec<_>>().join(" · ")
    );
    let cell = |o: &Option<String>| o.as_deref().map(|s| s.replace('\n', " / ").replace('|', "/")).unwrap_or_else(|| "*(rejected)*".into());
    for (i, en) in cues.iter().enumerate() {
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            i + 1,
            en.replace('\n', " / "),
            cell(&modes[0].out[i]),
            cell(&modes[1].out[i]),
            cell(&modes[2].out[i])
        ));
    }
    std::fs::write(&out_path, md).expect("write table");
    println!("table: {out_path}");
    // Free the model before exit: llama.cpp's Metal teardown asserts that no GPU buffers remain.
    drop(t);
    std::process::exit(i32::from(failed));
}
