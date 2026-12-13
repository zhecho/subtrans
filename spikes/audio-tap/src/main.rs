// THROWAWAY SPIKE: can a native Rust process hear Chrome's audio while Netflix (Widevine) plays?
// Usage: cargo run --release -- [app-name-substring] [seconds]
// Lists audio-capable apps, captures the matching one at 16 kHz mono i16,
// prints per-second loudness, and writes capture.wav for listening.
use capture_system_or_process_audio::{
    ByteOrder, CaptureManager, Channel, DiscoveryQuery, DitherMode, Format, Layout,
    OutputConverterConfig, SampleType, Stop, discover_query, request,
};
use std::{sync::Arc, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let needle = args.get(1).cloned().unwrap_or_else(|| "Chrome".into()).to_lowercase();
    let seconds: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20);

    let catalog = discover_query(&DiscoveryQuery::default())?;
    println!("Applications seen by the tap:");
    for t in &catalog.applications {
        println!(
            "  name={:?} pid={:?} active_audio={:?}",
            t.name().map(|s| s.as_ref()),
            t.pid(),
            t.active_audio()
        );
    }

    let target = catalog
        .applications
        .iter()
        .filter(|t| t.name().map(|n| n.to_lowercase().contains(&needle)).unwrap_or(false))
        .max_by_key(|t| t.active_audio() == Some(true))
        .cloned()
        .ok_or_else(|| format!("no application matching {needle:?}"))?;
    println!("\nCapturing {:?} for {seconds}s ...", target.name().map(|s| s.as_ref()));

    let mono_16k = Format::new(
        SampleType::I16,
        ByteOrder::Little,
        16_000,
        1,
        Layout::Known(Arc::from([Channel::Mono])),
    )
    .expect("valid format");
    let req = request(vec![target])
        .with_output_converter(Some(OutputConverterConfig::new(mono_16k, DitherMode::Tpdf)));
    let mut manager = CaptureManager::open(req)?;

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut wav = hound::WavWriter::create("capture.wav", spec)?;
    let mut buf = vec![0u8; 16_000 * 2];
    let mut loud_seconds = 0;
    let started = std::time::Instant::now();

    for sec in 0..seconds {
        // read_into returns whatever is available (~10 ms packets): accumulate a full second.
        let mut samples: Vec<i16> = Vec::with_capacity(16_000);
        while samples.len() < 16_000 {
            let want = 16_000 - samples.len();
            let res = manager
                .read_into(&mut buf[..want * 2], want, Duration::from_millis(1500))
                .map_err(|e| format!("read: {e:?}"))?;
            samples.extend(
                buf[..res.frames * 2]
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]])),
            );
        }
        let res_frames = samples.len();
        let rms = if samples.is_empty() {
            0.0
        } else {
            (samples.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum::<f64>()
                / samples.len() as f64)
                .sqrt()
        };
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        if rms > 0.005 {
            loud_seconds += 1;
        }
        println!(
            "  t={:>2}s frames={:>5} rms={:.4} peak={:>5} {}",
            sec,
            res_frames,
            rms,
            peak,
            "#".repeat((rms * 400.0).min(60.0) as usize)
        );
        for s in samples {
            wav.write_sample(s)?;
        }
    }
    wav.finalize()?;
    manager.stop(Stop::Drain);
    manager.wait_cleanup(Duration::from_secs(2));

    println!(
        "\nRESULT: {loud_seconds}/{seconds} seconds had audible signal -> {}",
        if loud_seconds > seconds / 4 { "AUDIO CAPTURED (not silenced)" } else { "SILENT / mostly silent" }
    );
    println!("Wrote capture.wav ({:.1}s wall clock)", started.elapsed().as_secs_f64());
    Ok(())
}
