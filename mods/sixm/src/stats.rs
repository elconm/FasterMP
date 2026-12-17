//! How smoothly each other player is shown here, in numbers, sent to the
//! server every few seconds (`sixm:stats`; the `stats` resource logs it and
//! `tools/sixm-stats.py` sums it up). Numbers only: no names, no positions.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use larp_net::PlayerState;

const EVERY: Duration = Duration::from_secs(10);

/// One player's puppet over the last window.
#[derive(Debug, Default)]
pub struct Window {
    since: Option<Instant>,
    /// Our frames: how many, the longest (s), and the last one's time.
    frames: u32,
    frame_max: f32,
    last_frame: Option<Instant>,
    /// Their states: the newest counted, how many came, how many were lost,
    /// the longest wait between two (s).
    newest: Option<(u32, Instant)>,
    got: u32,
    lost: u32,
    wait_max: f32,
    /// Frames shown past the newest state (guessed).
    late: u32,
    /// Their vehicle here: frames steered, metres off (sum, most), times put
    /// in place, and the change in its velocity a frame (flat, up).
    drove: u32,
    off_sum: f32,
    off_max: f32,
    snaps: u32,
    flat: f32,
    up: f32,
}

static OUT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// One thing that happened (a car put in place, freed), as numbers: at most a
/// few a window. `ev=` lines go with the rest to the server's log.
/// The runner this game runs on, as one word for the join line: what the FasterMP
/// launcher said, else the program's own name. Nothing else about the PC.
pub fn runner() -> &'static str {
    const KNOWN: &[&str] = &["larp", "vodka", "minixs", "darner", "jaxe", "revictory", "victory"];
    let said = std::env::var("SIXM_RUNNER").ok();
    let name = said.or_else(|| {
        std::env::current_exe().ok()?.file_stem()?.to_str().map(str::to_ascii_lowercase)
    });
    match name.as_deref() {
        Some("foxhound") => "victory",
        Some(n) => KNOWN.iter().find(|k| **k == n).copied().unwrap_or("other"),
        None => "other",
    }
}

pub fn event(line: String) {
    // One kind a second at most: a stuck crowd of cars sent 35 `ev=freed` in 4 s.
    static LAST: Mutex<Vec<(String, Instant, u32)>> = Mutex::new(Vec::new());
    let kind = line.split(' ').next().unwrap_or("").to_owned();
    let mut line = line;
    {
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        match last.iter_mut().find(|(k, _, _)| *k == kind) {
            Some((_, at, skipped)) if at.elapsed() < Duration::from_secs(1) => {
                *skipped += 1;
                return;
            }
            Some((_, at, skipped)) => {
                if *skipped > 0 {
                    line = format!("{line} skipped={skipped}");
                }
                (*at, *skipped) = (Instant::now(), 0);
            }
            None => last.push((kind, Instant::now(), 0)),
        }
    }
    crate::recorder::note(format!("E {line}"));
    let mut out = OUT.lock().unwrap_or_else(PoisonError::into_inner);
    if out.len() < 48 {
        out.push(line);
    }
}

/// Queues a line for the server without ever waiting: it is dropped when the
/// queue is in use or full. For what is said when the game is already slow.
pub fn offer(line: String) {
    if let Ok(mut out) = OUT.try_lock() && out.len() < 48 {
        out.push(line);
    }
}

/// The reports waiting to be sent.
pub fn take() -> Vec<String> {
    std::mem::take(&mut OUT.lock().unwrap_or_else(PoisonError::into_inner))
}

impl Window {
    /// A frame in which player `id` was shown, `behind` the newest state
    /// allowed before it is guessing.
    pub fn frame(&mut self, id: u32, history: &VecDeque<(PlayerState, Instant)>, now: Instant, behind: Duration, rtt: Option<Duration>) {
        self.since.get_or_insert(now);
        if let Some(last) = self.last_frame.replace(now) {
            self.frame_max = self.frame_max.max(now.saturating_duration_since(last).as_secs_f32());
        }
        self.frames += 1;
        for (s, at) in history {
            match self.newest {
                Some((seq, _)) if s.seq <= seq => continue,
                Some((seq, when)) => {
                    self.lost += (s.seq - seq - 1).min(100);
                    self.wait_max = self.wait_max.max(at.saturating_duration_since(when).as_secs_f32());
                }
                None => {}
            }
            self.newest = Some((s.seq, *at));
            self.got += 1;
        }
        if history.back().is_some_and(|(_, at)| now.saturating_duration_since(*at) > behind) {
            self.late += 1;
        }
        if self.since.is_some_and(|at| now.saturating_duration_since(at) >= EVERY) {
            let per = |sum: f32| if self.drove > 0 { sum / self.drove as f32 } else { 0.0 };
            let line = format!(
                "peer={id} frames={} frame_max_ms={:.0} got={} lost={} wait_max_ms={:.0} late={} rtt_ms={:.0} drove={} off_m={:.2} off_max_m={:.2} snaps={} shake_flat={:.3} shake_up={:.3}",
                self.frames,
                self.frame_max * 1000.0,
                self.got,
                self.lost,
                self.wait_max * 1000.0,
                self.late,
                rtt.map_or(0.0, |r| r.as_secs_f32() * 1000.0),
                self.drove,
                per(self.off_sum),
                self.off_max,
                self.snaps,
                per(self.flat),
                per(self.up),
            );
            let mut out = OUT.lock().unwrap_or_else(PoisonError::into_inner);
            if out.len() < 64 {
                out.push(line);
            }
            *self = Window { since: Some(now), newest: self.newest, last_frame: self.last_frame, ..Window::default() };
        }
    }

    /// A frame its vehicle was steered.
    pub fn drove(&mut self, off: f32, flat: f32, up: f32) {
        self.drove += 1;
        self.off_sum += off;
        self.off_max = self.off_max.max(off);
        self.flat += flat;
        self.up += up;
    }

    pub fn snapped(&mut self) {
        self.snaps += 1;
    }
}

#[test]
fn runner_is_one_known_word() {
    assert!(["larp", "vodka", "minixs", "darner", "jaxe", "revictory", "victory", "other"].contains(&runner()));
}

#[test]
fn an_offer_never_waits() {
    let busy = OUT.lock().unwrap_or_else(PoisonError::into_inner);
    let start = Instant::now();
    offer("ev=offer_test_busy".into());
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(!busy.iter().any(|l| l == "ev=offer_test_busy"));
}
