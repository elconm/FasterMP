//! Says which part of sixm is slow when the frame rate falls: while joined,
//! a 5 s window under 15 fps is told to the server, at most twice a minute.
//! Nothing here waits: no file, and a busy queue drops the line.
//! `ours_ms` is all of sixm's tick per frame; when it is small, the
//! time goes to the game or the graphics card. Numbers only: no names, no
//! places. `SIXM_LOW_FPS=0` turns it off.

use std::{cell::RefCell, time::{Duration, Instant}};

thread_local! {
    // One tick's costs, on the thread that runs it.
    static STATE: RefCell<State> = RefCell::new(State::default());
}
// The frame count over all ticks. The game runs the tick on its job workers,
// a different one from frame to frame: counted per thread, each saw a part
// of the frames, and every player was told at 2 to 7 fps (193's public
// server: up to 11 reports from one player in the same second).
static SHARED: std::sync::LazyLock<std::sync::Mutex<State>> = std::sync::LazyLock::new(Default::default);
#[derive(Default)]
struct State {
    active: bool,
    remaining: u16,
    joined: bool,
    shown: usize,
    charged: Duration,
    last: Option<Instant>,
    sent: Option<Instant>,
    window: Window,
}

#[derive(Default)]
struct Window {
    elapsed: Duration,
    worst: Duration,
    ours: Duration,
    frames: u64,
    parts: Vec<(&'static str, Duration)>,
}

pub fn begin() -> Option<Instant> {
    static ENABLED: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("SIXM_LOW_FPS").as_deref() != Ok("0"));
    if !*ENABLED { return None; }
    let start = Instant::now();
    STATE.with_borrow_mut(|s| {
        s.active = true;
        s.remaining = 2048;
        s.joined = false;
        s.shown = 0;
        s.charged = Duration::ZERO;
    });
    Some(start)
}

pub fn joined(value: bool) { STATE.with_borrow_mut(|s| s.joined = value); }
pub fn shown() { STATE.with_borrow_mut(|s| s.shown += 1); }
pub fn mark() -> Duration { STATE.with_borrow(|s| s.charged) }

pub fn charge(name: &'static str, before: Duration, took: Duration) {
    STATE.with_borrow_mut(|s| {
        if s.active { s.charge(name, before, took); }
    });
}

impl State {
    fn charge(&mut self, name: &'static str, before: Duration, took: Duration) {
        // Completed descendants already contributed their exclusive times.
        let own = took.saturating_sub(self.charged.saturating_sub(before));
        self.charged += own;
        if let Some((_, total)) = self.window.parts.iter_mut().find(|p| p.0 == name) {
            *total += own;
        } else {
            self.window.parts.push((name, own));
        }
    }

    fn finish(&mut self, now: Instant, tick: Duration) -> Option<String> {
        self.active = false;
        // Counted joined or not: `costs` in F9 compares the two.
        let Some(last) = self.last.replace(now) else {
            let mut parts = std::mem::take(&mut self.window.parts);
            parts.clear();
            self.window = Window { parts, ..Default::default() };
            return None;
        };
        self.charge("other", Duration::ZERO, tick);
        let w = &mut self.window;
        let interval = now - last;
        w.elapsed += interval;
        w.worst = w.worst.max(interval);
        w.ours += tick;
        w.frames += 1;
        if w.elapsed < Duration::from_secs(5) { return None; }
        let mut parts = std::mem::take(&mut w.parts);
        let fps = w.frames as f64 / w.elapsed.as_secs_f64();
        let avg = |d: Duration| d.as_secs_f64() * 1000. / w.frames as f64;
        parts.sort_unstable_by_key(|p| std::cmp::Reverse(p.1));
        let list = |n: usize| parts.iter().take(n).map(|(name, d)| {
            format!("{}={:.2}", name.replace(['/', ' '], "_"), avg(*d))
        }).collect::<Vec<_>>().join(" ");
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!(
            "{} ticks a second over {:.1} s ({}), {:.1} ms apart, worst {} ms, ours {:.2} ms a tick, {} repeat ticks in a frame skipped: {}",
            fps.round(), w.elapsed.as_secs_f64(), if self.joined { "joined" } else { "not joined" },
            1000. / fps, w.worst.as_millis(), avg(w.ours),
            REPEATS.swap(0, std::sync::atomic::Ordering::Relaxed), list(12)));
        let report = if self.joined && u128::from(w.frames) * 1_000_000_000 < 15 * w.elapsed.as_nanos()
            && self.sent.is_none_or(|t| now - t >= Duration::from_secs(30))
        {
            self.sent = Some(now);
            Some(format!("ev=low_fps fps={fps:.2} shown={} ours_ms={:.2} worst_frame_ms={} parts={}",
                self.shown, avg(w.ours), w.worst.as_millis(), list(5)))
        } else { None };
        parts.clear();
        self.window = Window { parts, ..Default::default() };
        report
    }
}

/// The game's frame of the last tick that ran. The runner may call the tick
/// more than once a frame (larp: once per script collection, about twice):
/// everything sixm does is per frame, so a second tick in the same frame is
/// skipped. `SIXM_EVERY_TICK=1` runs every tick as before.
static FRAME: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
static REPEATS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// False for a tick in a frame that already had one (`frame` from
/// GET_FRAME_COUNT; none: every tick runs).
pub fn first_in_frame(frame: Option<u32>) -> bool {
    static EVERY: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("SIXM_EVERY_TICK").as_deref() == Ok("1"));
    if *EVERY { return true; }
    let mut last = FRAME.lock().unwrap_or_else(|e| e.into_inner());
    if repeat(&mut last, frame) {
        REPEATS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return false;
    }
    true
}

fn repeat(last: &mut Option<u32>, frame: Option<u32>) -> bool {
    if frame.is_some() && *last == frame { return true; }
    *last = frame;
    false
}

#[test]
fn a_second_tick_in_a_frame_is_a_repeat() {
    let mut last = None;
    assert!(!repeat(&mut last, Some(7)));
    assert!(repeat(&mut last, Some(7)));
    assert!(!repeat(&mut last, Some(8)));
    assert!(!repeat(&mut last, None) && !repeat(&mut last, None), "no frame count: every tick runs");
}

/// The last 5 s window, joined or not, for `costs` in F9.
static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// `costs` in F9: the frame rate and what sixm's own tick took, by part.
pub fn command() -> String {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
        .unwrap_or_else(|| "no 5 s window yet: try again in a few seconds".to_owned())
}

pub fn end(start: Option<Instant>) {
    let Some(start) = start else { return };
    let now = Instant::now();
    let tick = STATE.with_borrow_mut(|s| {
        s.active = false;
        (s.joined, s.shown, s.charged, std::mem::take(&mut s.window.parts))
    });
    if let Some(line) = SHARED.lock().unwrap_or_else(|e| e.into_inner()).finish_tick(now, now - start, tick) {
        crate::stats::offer(line);
    }
}

type Tick = (bool, usize, Duration, Vec<(&'static str, Duration)>);

impl State {
    /// One tick, from whichever thread ran it, into the shared count.
    fn finish_tick(&mut self, now: Instant, took: Duration, (joined, shown, charged, parts): Tick) -> Option<String> {
        self.joined = joined;
        self.shown = shown;
        self.charged = charged;
        for (name, d) in parts {
            match self.window.parts.iter_mut().find(|p| p.0 == name) {
                Some((_, total)) => *total += d,
                None => self.window.parts.push((name, d)),
            }
        }
        self.finish(now, took)
    }
}

#[test]
fn ticks_on_different_threads_are_one_frame_count() {
    let t = Instant::now();
    let at = |us: u64| t + Duration::from_micros(us);
    // 60 frames a second: no report.
    let mut shared = State::default();
    let fast = (0..=600u64).filter(|i| shared.finish_tick(at(16_667 * i), Duration::from_millis(1),
        (true, 0, Duration::from_micros(500), vec![("net", Duration::from_micros(500))])).is_some()).count();
    assert_eq!(fast, 0, "60 fps is not low");
    // 10 fps is, with the parts of every tick.
    let mut slow = State::default();
    let lines = (0..=60u64).filter_map(|i| slow.finish_tick(at(100_000 * i), Duration::from_millis(1),
        (true, 0, Duration::from_micros(500), vec![("net", Duration::from_micros(500))]))).collect::<Vec<_>>();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("fps=10.00") && lines[0].contains("net=0.50"), "{}", lines[0]);
}

#[test]
fn nested_costs_and_rate_limit() {
    let t = Instant::now();
    let mut s = State { joined: true, last: Some(t), ..Default::default() };
    for i in 1..=7 {
        s.charged = Duration::ZERO;
        s.charge("net/objects", Duration::ZERO, Duration::from_millis(20));
        s.charge("net", Duration::ZERO, Duration::from_millis(30));
        let line = s.finish(t + Duration::from_secs(i*5), Duration::from_millis(32));
        assert_eq!(line.is_some(), i == 1 || i == 7);
        if let Some(line) = line {
            assert!(line.contains("ours_ms=32.00"));
            assert!(line.contains("parts=net_objects=20.00 net=10.00 other=2.00"));
            assert!(line.len() < 400 && line.bytes().all(|b| b.is_ascii_alphanumeric() || b"_=. -".contains(&b)));
        }
    }
}

pub fn part<R>(frame: Option<Instant>, name: &'static str, f: impl FnOnce() -> R) -> R {
    if frame.is_none() { return f(); }
    let before = mark();
    let start = Instant::now();
    let result = f();
    charge(name, before, start.elapsed());
    result
}


/// Fine grained parts share the existing event, cooldown and five-part limit.
/// Work after exhaustion remains in its parent's exclusive time.
fn reserve(s: &mut State) -> Option<Duration> {
    if !s.active || s.remaining == 0 { return None; }
    s.remaining -= 1;
    Some(s.charged)
}

pub fn span<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    let Some(before) = STATE.with_borrow_mut(reserve) else { return f() };
    let start = Instant::now();
    let result = f();
    charge(name, before, start.elapsed());
    result
}

#[test]
fn fine_spans_are_capped_without_skipping_work() {
    STATE.with_borrow_mut(|s| *s = State { active: true, remaining: 2, ..State::default() });
    let mut calls = 0;
    for label in ["first", "second", "excess"] {
        span(label, || calls += 1);
    }
    assert_eq!(calls, 3);
    STATE.with_borrow_mut(|s| {
        assert_eq!(s.window.parts.len(), 2);
        assert_eq!(s.remaining, 0);
        *s = State::default();
    });
}
