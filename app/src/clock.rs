//! Playback clock: anchored on the helper's ticks, interpolated with a monotonic clock.

use serde::{Deserialize, Serialize};
use std::time::Instant;

/// A tick whose time differs from the predicted position by more than this is a seek.
pub const SEEK_THRESHOLD_MS: u64 = 1500;

/// The helper ticks every 250 ms while the video really plays. No tick for longer than this means
/// the player stalled (rebuffering keeps `paused` false), so the position stops advancing.
pub const MAX_EXTRAPOLATION_MS: f64 = 1000.0;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct ClockTick {
    pub movie_id: String,
    pub current_time_s: f64,
    pub playing: bool,
    pub rate: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockEvent {
    Continuous,
    Seeked { to_ms: u64 },
    NewMovie,
}

#[derive(Clone, Debug)]
struct Anchor {
    time_ms: u64,
    at: Instant,
    playing: bool,
    rate: f64,
}

impl Anchor {
    fn position_ms(&self, now: Instant) -> u64 {
        if !self.playing {
            return self.time_ms;
        }
        let elapsed = (now.saturating_duration_since(self.at).as_secs_f64() * 1000.0).min(MAX_EXTRAPOLATION_MS);
        self.time_ms + (elapsed * self.rate.max(0.0)).round() as u64
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlaybackClock {
    movie_id: Option<String>,
    anchor: Option<Anchor>,
}

impl PlaybackClock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, tick: &ClockTick, now: Instant) -> ClockEvent {
        let time_ms = (tick.current_time_s.max(0.0) * 1000.0).round() as u64;
        let event = if self.movie_id.as_deref() != Some(tick.movie_id.as_str()) {
            self.movie_id = Some(tick.movie_id.clone());
            ClockEvent::NewMovie
        } else {
            match &self.anchor {
                Some(a) if a.position_ms(now).abs_diff(time_ms) > SEEK_THRESHOLD_MS => {
                    ClockEvent::Seeked { to_ms: time_ms }
                }
                _ => ClockEvent::Continuous,
            }
        };
        self.anchor = Some(Anchor { time_ms, at: now, playing: tick.playing, rate: tick.rate });
        event
    }

    pub fn position_ms(&self, now: Instant) -> Option<u64> {
        self.anchor.as_ref().map(|a| a.position_ms(now))
    }

    /// Whether the last tick said the video plays (false before any tick).
    pub fn playing(&self) -> bool {
        self.anchor.as_ref().is_some_and(|a| a.playing)
    }

    pub fn movie_id(&self) -> Option<&str> {
        self.movie_id.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn tick(movie: &str, t: f64, playing: bool, rate: f64) -> ClockTick {
        ClockTick { movie_id: movie.into(), current_time_s: t, playing, rate }
    }

    #[test]
    fn stalled_ticks_do_not_run_ahead() {
        // While Netflix rebuffers the video stays "playing" but ticks stop: the line must not
        // run ahead of the frozen picture by more than a moment.
        let t0 = Instant::now();
        let mut c = PlaybackClock::new();
        c.update(&tick("1", 10.0, true, 1.0), t0);
        assert_eq!(c.position_ms(t0 + Duration::from_millis(500)), Some(10_500));
        let later = c.position_ms(t0 + Duration::from_secs(5)).unwrap();
        assert!(later <= 11_000, "ran ahead to {later} ms during a stall");
        // Ticks resuming at the frozen spot are not a seek.
        assert_eq!(c.update(&tick("1", 10.2, true, 1.0), t0 + Duration::from_secs(5)), ClockEvent::Continuous);
    }
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn interpolates_while_playing() {
        let (mut c, t0) = (PlaybackClock::new(), Instant::now());
        c.update(&tick("m", 10.0, true, 1.0), t0);
        assert_eq!(c.position_ms(t0 + ms(500)), Some(10_500));
    }

    #[test]
    fn rate_scales() {
        let (mut c, t0) = (PlaybackClock::new(), Instant::now());
        c.update(&tick("m", 10.0, true, 1.5), t0);
        assert_eq!(c.position_ms(t0 + ms(1000)), Some(11_500));
    }

    #[test]
    fn pause_freezes() {
        let (mut c, t0) = (PlaybackClock::new(), Instant::now());
        c.update(&tick("m", 10.0, false, 1.0), t0);
        assert_eq!(c.position_ms(t0 + ms(5000)), Some(10_000));
    }

    #[test]
    fn small_drift_is_continuous() {
        let (mut c, t0) = (PlaybackClock::new(), Instant::now());
        c.update(&tick("m", 10.0, true, 1.0), t0);
        assert_eq!(c.update(&tick("m", 10.6, true, 1.0), t0 + ms(500)), ClockEvent::Continuous);
    }

    #[test]
    fn jump_is_seek() {
        let (mut c, t0) = (PlaybackClock::new(), Instant::now());
        c.update(&tick("m", 10.0, true, 1.0), t0);
        assert_eq!(
            c.update(&tick("m", 300.0, true, 1.0), t0 + ms(250)),
            ClockEvent::Seeked { to_ms: 300_000 }
        );
        assert_eq!(c.position_ms(t0 + ms(250)), Some(300_000));
    }

    #[test]
    fn new_movie_resets() {
        let (mut c, t0) = (PlaybackClock::new(), Instant::now());
        c.update(&tick("a", 10.0, true, 1.0), t0);
        assert_eq!(c.update(&tick("b", 0.5, true, 1.0), t0 + ms(100)), ClockEvent::NewMovie);
        assert_eq!(c.movie_id(), Some("b"));
        assert_eq!(c.position_ms(t0 + ms(100)), Some(500));
    }

    #[test]
    fn none_before_first_tick() {
        assert_eq!(PlaybackClock::new().position_ms(Instant::now()), None);
        assert_eq!(PlaybackClock::new().movie_id(), None);
    }
}
