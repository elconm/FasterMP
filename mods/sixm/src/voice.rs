//! Nearby push-to-talk voice on Windows. Device I/O stays off the game thread.
use cpal::{FromSample, Sample, SampleFormat, SizedSample, traits::{DeviceTrait, HostTrait, StreamTrait}};
use larp_mod_api::Mod;
use larp_net::{Client, proto::{LEGACY_VOICE_LEN, MAX_OPUS_VOICE, OPUS_VOICE_MARKER, VoiceEffect, VoiceKey, compact_voice, voice_extension}};
use opus_pure::{Application, OpusEncoder, OpusDecoder};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering}, mpsc::{self, Receiver, SyncSender}},
    io::{self, ErrorKind},
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const RATE: u32 = 16000;
const MIC_RATE: u32 = 48000;
const MIC_SAMPLES: usize = MIC_RATE as usize / 50;
const MODEL_FRAME: usize = nnnoiseless::DenoiseState::FRAME_SIZE;
const SAMPLES: usize = 320;
const MARKER: u8 = 0x61;
const WIRE: usize = LEGACY_VOICE_LEN;
const STALE: Duration = Duration::from_millis(180);
const HOLD: Duration = Duration::from_millis(140);
const MAX_SPEAKERS: usize = 8;
const OFF_FILE: &str = "voice-off.txt";
const PREF_FILE: &str = "voice-settings.json";
const DEFAULT_MIC: u16 = 100;
const DEFAULT_OUTPUT: u16 = 100;
static NOISE_SUPPRESSION: AtomicBool = AtomicBool::new(true);
static MIC_GAIN: AtomicU32 = AtomicU32::new(DEFAULT_MIC as u32);
static OUTPUT_GAIN: AtomicU32 = AtomicU32::new(DEFAULT_OUTPUT as u32);
static EFFECTS: AtomicBool = AtomicBool::new(true);

/// The player's voice settings: on or off, noise suppression, the
/// microphone's and the headphones' levels in percent, and whether voices heard
/// over a radio or a phone channel sound like one (`effects`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub enabled: bool,
    pub hot_mic: bool,
    pub noise_suppression: bool,
    pub mic: u16,
    pub output: u16,
    pub effects: bool,
}

impl Default for Preferences {
    fn default() -> Self { Self { enabled: true, hot_mic:false, noise_suppression: true, mic: DEFAULT_MIC, output: DEFAULT_OUTPUT, effects: true } }
}

/// The microphone's level (percent) can be set from 50 to 150.
pub const MIC_LEVELS: std::ops::RangeInclusive<u16> = 50..=150;
/// The headphones' level (percent) can be set from 0 to 150.
pub const OUTPUT_LEVELS: std::ops::RangeInclusive<u16> = 0..=150;
/// Both levels go in steps of this many percent.
pub const LEVEL_STEP: u16 = 25;

fn valid(p: Preferences) -> bool {
    MIC_LEVELS.contains(&p.mic)
        && p.mic.is_multiple_of(LEVEL_STEP)
        && OUTPUT_LEVELS.contains(&p.output)
        && p.output.is_multiple_of(LEVEL_STEP)
}

/// The voice settings in use now.
pub fn preferences() -> Preferences {
    Preferences {
        enabled: ENABLED.load(Ordering::Acquire),
        hot_mic: HOT.load(Ordering::Acquire),
        noise_suppression: NOISE_SUPPRESSION.load(Ordering::Relaxed),
        mic: MIC_GAIN.load(Ordering::Relaxed) as u16,
        output: OUTPUT_GAIN.load(Ordering::Relaxed) as u16,
        effects: EFFECTS.load(Ordering::Relaxed),
    }
}

fn apply(p: Preferences) {
    if !p.hot_mic || !p.enabled { clear_badge(); }
    HOT.store(p.hot_mic, Ordering::Release);
    NOISE_SUPPRESSION.store(p.noise_suppression, Ordering::Relaxed);
    MIC_GAIN.store(p.mic.into(), Ordering::Relaxed);
    OUTPUT_GAIN.store(p.output.into(), Ordering::Relaxed);
    EFFECTS.store(p.effects, Ordering::Relaxed);
    ENABLED.store(p.enabled, Ordering::Release);
}

fn encode(p: Preferences) -> serde_json::Value {
    serde_json::json!({"enabled":p.enabled,"hotMic":p.hot_mic,"noiseSuppression":p.noise_suppression,"mic":p.mic,"output":p.output,"effects":p.effects})
}

fn decode(v: &serde_json::Value) -> Option<Preferences> {
    let p = Preferences { enabled:v["enabled"].as_bool()?,
        hot_mic: v.get("hotMic").map_or(Some(false), |x| x.as_bool())?,
        // Older settings did not store this flag. Preserve their other preferences.
        noise_suppression: match v.get("noiseSuppression") { Some(x) => x.as_bool()?, None => true },
        mic:u16::try_from(v["mic"].as_u64()?).ok()?,
        output:u16::try_from(v["output"].as_u64()?).ok()?,
        // Settings from before it: the effects are on.
        effects: match v.get("effects") { Some(x) => x.as_bool()?, None => true } };
    valid(p).then_some(p)
}

/// The levels allowed before they were lowered: a file saved then may hold any of them.
const OLD_MIC_LEVELS: std::ops::RangeInclusive<u64> = 50..=400;
const OLD_OUTPUT_LEVELS: std::ops::RangeInclusive<u64> = 0..=200;

/// Settings read from this PC's file. A level that was valid before the limits
/// were lowered (up to 400% and 200%) is brought down to the new top, not
/// refused: a refused file starts voice off. Anything else is not fixed up,
/// so a broken file still fails and leaves voice (and hot mic) off.
fn decode_saved(v: &serde_json::Value) -> Option<Preferences> {
    let mut v = v.clone();
    for (key, old, now) in [("mic", OLD_MIC_LEVELS, MIC_LEVELS), ("output", OLD_OUTPUT_LEVELS, OUTPUT_LEVELS)] {
        if let Some(n) = v[key].as_u64().filter(|n| old.contains(n) && n.is_multiple_of(u64::from(LEVEL_STEP))) {
            v[key] = n.min(u64::from(*now.end())).into();
        }
    }
    decode(&v)
}

/// The voice settings for the Settings page. They are kept on this PC and
/// read at start, so they can be changed off a server or on one without
/// voice too (`running` says whether this server runs it).
pub fn settings_model() -> serde_json::Value {
    let levels = |r: std::ops::RangeInclusive<u16>| [*r.start(), *r.end()];
    serde_json::json!({"current":encode(preferences()),"defaults":encode(Preferences::default()),"running":crate::resources::voice_running(),
        "levels":{"mic":levels(MIC_LEVELS),"output":levels(OUTPUT_LEVELS)}})
}

pub fn save_settings(m: &Mod, body: &serde_json::Value) -> Result<(), String> {
    if body["previousHot"].as_bool() != Some(HOT.load(Ordering::Acquire)) {
        return Err("Voice settings changed. Reopen settings.".into());
    }
    let p = decode(body).ok_or("Invalid or out-of-range voice settings.")?;
    set_preferences(m, p)
}

/// Saves `p` and puts it to use at once: levels change while talking, and
/// turning voice off stops the microphone and the speakers. Kept for every
/// server, also when this one runs no voice.
pub fn set_preferences(m: &Mod, p: Preferences) -> Result<(), String> {
    if !valid(p) {
        return Err("Invalid or out-of-range voice settings.".into());
    }
    let changed = p.hot_mic != HOT.load(Ordering::Acquire);
    if let Err(err) = save_preferences(&m.data_dir(), p) {
        if !p.enabled || (changed && !p.hot_mic) {
            apply(p);
            stop();
            crate::ui::notify(m, "Voice preference not saved. Check it again next start.", 5000);
        }
        return Err(format!("Could not save voice settings: {err}"));
    }
    if changed {
        crate::ui::notify(m, hot_label(p.hot_mic), 3000);
    }
    apply(p);
    if !p.enabled {
        stop();
    }
    Ok(())
}

type Pcm = [f32; SAMPLES];
type MicPcm = [f32; MIC_SAMPLES];
type Capture = (u32, Instant, MicPcm);
type Encoded = (u32, Instant, Vec<u8>);

static HOT: AtomicBool = AtomicBool::new(false);
static BADGE: AtomicBool = AtomicBool::new(false);
static DRAWN: AtomicU64 = AtomicU64::new(u64::MAX);
static SEEN_AT: AtomicU64 = AtomicU64::new(0);
static SENDING: AtomicBool = AtomicBool::new(false);

pub fn badge() -> bool { BADGE.load(Ordering::Acquire) }
pub fn transmitting() -> bool { SENDING.load(Ordering::Acquire) }
// First badge submission establishes a floor, never permission. Wait until the
// renderer itself has made progress; do not renew by merely submitting again.
pub fn submitted(drawn: u64) {
    let _ = DRAWN.compare_exchange(u64::MAX, drawn, Ordering::AcqRel, Ordering::Acquire);
}
fn clear_badge() {
    BADGE.store(false, Ordering::Release);
    DRAWN.store(u64::MAX, Ordering::Release);
    SEEN_AT.store(0, Ordering::Release);
}
fn indicator(front: bool, hot: bool, m: &Mod) -> bool {
    if !front || !hot || !crate::ui::usable(m) {
        clear_badge();
        return false;
    }
    BADGE.store(true, Ordering::Release);
    let last = DRAWN.load(Ordering::Acquire);
    if last == u64::MAX { return false; }
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let now = START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
    let drawn = sixm_egui::status().drawn;
    if drawn > last {
        DRAWN.store(drawn, Ordering::Release);
        SEEN_AT.store(now, Ordering::Release);
    }
    let seen = SEEN_AT.load(Ordering::Acquire);
    seen != 0 && now.saturating_sub(seen) < HOLD.as_millis() as u64
}

fn hot_label(on: bool) -> &'static str {
    if on { "Hot mic on" } else { "Hot mic off" }
}

fn switch(m: &Mod, word: Option<&str>) -> Result<String,String> {
    let p = toggled(preferences(), word)?;
    set_preferences(m,p)?;
    Ok(hot_label(p.hot_mic).into())
}

fn toggled(mut p: Preferences, word: Option<&str>) -> Result<Preferences,String> {
    p.hot_mic = match word {
        Some("on") => true,
        Some("off") => false,
        None => !p.hot_mic,
        _ => return Err("voice hotmic [on|off]".into()),
    };
    if p.hot_mic && !p.enabled { return Err("Turn voice chat on first.".into()); }
    Ok(p)
}

const PRE: usize = 5; // 5 x 20 ms
const HANG: Duration = Duration::from_millis(400);
const SPEECH: f32 = 0.60;
const MAX_TX: usize = 60;
const AUTO: u32 = 1;
const PUSH: u32 = 2;
/// The Radio key is held: frames go to the radio channels as well.
const RADIO: u32 = 4;
/// The second Radio key is held: frames go to the `"radio2"` channels as well.
const RADIO2: u32 = 8;
/// The bits of a capture stamp that say how the microphone is open; the epoch is above them.
const MODE_BITS: u32 = 4;
const EPOCH_MASK: u32 = u32::MAX >> MODE_BITS;

fn want(key: bool, hot: bool, ui: bool, front: bool, enabled: bool) -> u32 {
    if !front || !enabled { return 0; }
    u32::from(hot) * AUTO | u32::from(key && !ui) * PUSH
}

/// What the Radio key adds to [`want`]: nothing, or [`PUSH`] and [`RADIO`]. It
/// opens the microphone only while the key is held (`key`, which only
/// `keys::radio_held` sets, from the key, mouse button or pad button the
/// player bound), the window is in front, voice is on, no menu has the key
/// (`ui`) and the server has said the player is on a radio channel (`armed`).
/// No script function, event or setting is an input.
fn radio_mode(key: bool, ui: bool, armed: bool, front: bool, enabled: bool) -> u32 {
    if key && !ui && armed && front && enabled {
        PUSH | RADIO
    } else {
        0
    }
}

/// What the second Radio key adds to [`want`]: nothing, or [`PUSH`] and [`RADIO2`]. The
/// same rule as [`radio_mode`] for its own key and its own word from the server
/// (`armed`). `radio` is what [`radio_mode`] gave: with both keys held the first
/// one talks and the second adds nothing, so a frame goes out with one key.
fn radio2_mode(key: bool, ui: bool, armed: bool, front: bool, enabled: bool, radio: u32) -> u32 {
    if radio == 0 && key && !ui && armed && front && enabled {
        PUSH | RADIO2
    } else {
        0
    }
}

/// Whether the microphone starts a new epoch, so that frames taken under the
/// old one are thrown away: when it closes, when hot mic or either Radio key
/// changes (a frame is sent marked as radio only if it was taken with that key
/// held), or when its lease ran out.
fn new_epoch(mode: u32, was: u32, expired: bool) -> bool {
    mode == 0 || (mode ^ was) & (AUTO | RADIO | RADIO2) != 0 || expired
}

fn capture_stamp(epoch: u32, mode: u32) -> u32 {
    epoch << MODE_BITS | mode
}
fn epoch_of(stamp: u32) -> u32 {
    stamp >> MODE_BITS
}

/// Set by the server's `sixm:voice:radio`: the player is on a radio channel,
/// so the Radio key does something. Only arms it; the key still has to be held.
static RADIO_ARMED: AtomicBool = AtomicBool::new(false);

pub fn set_radio_armed(on: bool) {
    RADIO_ARMED.store(on, Ordering::Release);
}

/// Set by the server's `sixm:voice:radio` (its second argument): the player is on a
/// `"radio2"` channel, so the second Radio key does something.
static RADIO2_ARMED: AtomicBool = AtomicBool::new(false);

pub fn set_radio2_armed(on: bool) {
    RADIO2_ARMED.store(on, Ordering::Release);
}

/// What `sixm:voice:radio` says: whether each Radio key has a channel. A server from before
/// the second key sends one boolean, and the second key is then never armed.
pub fn armed_by(args: &[serde_json::Value]) -> (bool, bool) {
    let on = |i: usize| args.get(i).and_then(|v| v.as_bool()).unwrap_or(false);
    (on(0), on(1))
}

/// Whether the frames being taken now go out as radio, as `voice_tick` last
/// left it. It only reports the mode the key and the other inputs already
/// gave: nothing reads it back into [`radio_mode`], and there is no setter
/// outside this file.
static RADIO_OPEN: AtomicBool = AtomicBool::new(false);
/// Whether those frames go out with the second Radio key, as `voice_tick` last left it.
/// Only meaningful while [`RADIO_OPEN`] is set, which it is also for the second key.
static RADIO2_OPEN: AtomicBool = AtomicBool::new(false);

/// Whether a capture taken in `mode` is sent as radio, with either key (the bits the send tests).
fn sends_as_radio(mode: u32) -> bool {
    mode & (RADIO | RADIO2) != 0
}

/// The Radio key a capture taken in `mode` is sent with: the first key's tag, the second's, or none (a plain frame).
fn sent_with(mode: u32) -> Option<VoiceKey> {
    if mode & RADIO != 0 {
        Some(VoiceKey::Radio)
    } else if mode & RADIO2 != 0 {
        Some(VoiceKey::Radio2)
    } else {
        None
    }
}

/// True while this player talks on the radio, with either key. Read-only for scripts.
pub fn radio_open() -> bool {
    RADIO_OPEN.load(Ordering::Acquire)
}

/// Which Radio key the player talks with now: `"radio"` or `"radio2"`, none when
/// they are not talking on the radio. Read-only for scripts.
pub fn radio_key() -> Option<&'static str> {
    match (radio_open(), RADIO2_OPEN.load(Ordering::Acquire)) {
        (false, _) => None,
        (true, false) => Some("radio"),
        (true, true) => Some("radio2"),
    }
}

#[derive(Default)]
struct SpeechGate {
    pending: VecDeque<(Instant, Pcm)>,
    last: Option<Instant>,
}

impl SpeechGate {
    fn feed(&mut self, at: Instant, frame: Pcm, speech: f32, mode: u32,
            mut send: impl FnMut(Instant, Pcm)) {
        if mode & AUTO != 0 && speech >= SPEECH { self.last = Some(at); }
        let speaking = self.last.is_some_and(|t| at.saturating_duration_since(t) <= HANG);
        if mode & PUSH != 0 || speaking {
            for (time, pcm) in self.pending.drain(..) {
                // Preserve actual capture time. Never make expired audio look new.
                if at.saturating_duration_since(time) <= HOLD { send(time,pcm); }
            }
            send(at,frame);
        } else if mode & AUTO != 0 {
            if self.pending.len() == PRE { self.pending.pop_front(); }
            self.pending.push_back((at,frame));
        }
    }
}

#[derive(Default)]
struct Budget(VecDeque<Instant>);
impl Budget {
    fn admit(&mut self, now: Instant) -> bool {
        while self.0.front().is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(1)) {
            self.0.pop_front();
        }
        if self.0.len() >= MAX_TX { return false; }
        self.0.push_back(now);
        true
    }
}
type Play = (u32, u32, Arc<[u8]>, Instant, Option<VoiceEffect>);

static ENABLED: AtomicBool = AtomicBool::new(false);
static SEQ: AtomicU32 = AtomicU32::new(1);
static AUDIO: Mutex<Option<Audio>> = Mutex::new(None);
static MUTED: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

/// The players this one muted, in this session.
pub fn mutes() -> Vec<u32> {
    let mut ids: Vec<u32> = MUTED.lock().unwrap_or_else(|e| e.into_inner()).iter().flatten().copied().collect();
    ids.sort_unstable();
    ids
}

/// Whether this one muted player `id`, in this session.
pub fn muted(id: u32) -> bool {
    MUTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|m| m.contains(&id))
}

/// Mutes player `id`, or hears them again, until this session ends.
pub fn set_muted(id: u32, mute: bool) {
    let mut muted = MUTED.lock().unwrap_or_else(|e| e.into_inner());
    let muted = muted.get_or_insert_with(HashSet::new);
    if mute { muted.insert(id); } else { muted.remove(&id); }
}

/// When each player was last heard, and this one last sent its voice: who
/// is talking, for the Players list.
static HEARD: Mutex<Option<HashMap<u32, Instant>>> = Mutex::new(None);
static SENT: Mutex<Option<Instant>> = Mutex::new(None);
/// How long after the last voice heard a player still shows as talking:
/// frames come every 20 ms, so a short pause is not an end.
const STILL_TALKING: Duration = Duration::from_millis(400);

/// Whether player `id` (or this one, `None`) talked a moment ago.
pub fn talking(id: Option<u32>) -> bool {
    let at = match id {
        Some(id) => HEARD
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|h| h.get(&id).copied()),
        None => *SENT.lock().unwrap_or_else(|e| e.into_inner()),
    };
    at.is_some_and(|at| at.elapsed() < STILL_TALKING)
}

pub(crate) fn new_session() {
    *MUTED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *HEARD.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *SENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // The next game's decoder and wideband negotiation also start clean.
    stop();
}

// An explicitly requested, bounded test. Only counts and device states
// leave the client; no samples, level values, names, or device identifiers.
static DIAG: Mutex<Option<Diagnostic>> = Mutex::new(None);
static CAPTURED: AtomicU32 = AtomicU32::new(0);
static MIC_ERRORS: AtomicU32 = AtomicU32::new(0);
static MIC_OPENED: AtomicU32 = AtomicU32::new(0);
static MIXED: AtomicU32 = AtomicU32::new(0);
static AUDIBLE_CALLBACKS: AtomicU32 = AtomicU32::new(0);
const DIAG_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Default)]
struct TickCounts {
    key: u32,
    focus_block: u32,
    ui_block: u32,
    talk: u32,
    tx: u32,
    signal: u32,
    rx: u32,
    queued: u32,
    muted: u32,
}

struct Diagnostic {
    until: Instant,
    next: Instant,
    before: [u32; 5],
    ticks: TickCounts,
}

fn audio_counts() -> [u32; 5] {
    [&CAPTURED, &MIC_OPENED, &MIC_ERRORS, &MIXED, &AUDIBLE_CALLBACKS]
        .map(|count| count.load(Ordering::Relaxed))
}

impl Diagnostic {
    fn new(now: Instant) -> Self {
        Self { until: now + Duration::from_secs(30), next: now + DIAG_INTERVAL,
            before: audio_counts(), ticks: TickCounts::default() }
    }

    fn report(&mut self, now: Instant, joined: bool, output: u8) -> Option<String> {
        if now < self.next { return None; }
        self.next = now + DIAG_INTERVAL;
        let current = audio_counts();
        let [captured, opened, mic_errors, mixed, play] =
            std::array::from_fn(|i| current[i].wrapping_sub(self.before[i]));
        self.before = current;
        let t = std::mem::take(&mut self.ticks);
        let enabled = u8::from(ENABLED.load(Ordering::Acquire));
        let joined = u8::from(joined);
        Some(format!(
            "ev=voice_diag build={} enabled={enabled} joined={joined} key={} focus_block={} ui_block={} talk={} mic_open={opened} mic_err={mic_errors} capture={captured} tx={} signal={} rx={} queued={} muted={} mixed={mixed} speaker={output} play={play}",
            crate::update::BUILD, t.key, t.focus_block, t.ui_block, t.talk, t.tx, t.signal, t.rx, t.queued, t.muted))
    }
}

struct Audio {
    stop: Arc<AtomicBool>,
    capture: Arc<AtomicU32>,
    epoch: u32,
    mode: u32,
    budget: Budget,
    warned: bool,
    last_tx: Option<Instant>,
    lease: Arc<Mutex<Option<Instant>>>,
    input: Arc<AtomicU8>,
    output: Arc<AtomicU8>,
    play: SyncSender<Play>,
    heard: Receiver<Encoded>,
    announced: bool,
    worker: JoinHandle<()>,
}

// Keep quiet speech linear; roll off peaks instead of hard clipping.
fn boosted(sample: f32, percent: u32) -> f32 {
    if !sample.is_finite() { return 0.0; }
    let scaled = sample * (percent as f32 * 0.01);
    let a = scaled.abs();
    if a <= 0.65 { return scaled; }
    let peak = (a - 0.65).min(100.0);
    scaled.signum() * (0.65 + 0.33 * peak / (0.33 + peak))
}

fn compand(sample: f32) -> u8 {
    let x = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
    (128.0 + 127.0 * x.signum() * (255.0 * x.abs()).ln_1p() / 256.0_f32.ln()).round() as u8
}

fn expand(sample: u8) -> f32 {
    let x = ((f32::from(sample) - 128.0) / 127.0).clamp(-1.0, 1.0);
    x.signum() * (x.abs() * 256.0_f32.ln()).exp_m1() / 255.0
}

struct Resampler {
    phase: u32,
    sum: f32,
    n: u32,
    frame: MicPcm,
    index: usize,
}

impl Resampler {
    fn new() -> Self {
        Self { phase:0, sum:0.0, n:0, frame:[0.0; MIC_SAMPLES], index:0 }
    }

    fn push(&mut self, sample: f32, device_rate: u32) -> Option<MicPcm> {
        self.sum += if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
        self.n += 1;
        self.phase += MIC_RATE;
        if self.phase < device_rate { return None; }
        let sample = self.sum / self.n as f32;
        self.sum = 0.0;
        self.n = 0;
        let mut frame = None;
        while self.phase >= device_rate {
            self.phase -= device_rate;
            self.frame[self.index] = sample;
            self.index += 1;
            if self.index == MIC_SAMPLES { self.index = 0; frame = Some(self.frame); }
        }
        frame
    }
}

// Denoise before mic gain and normalization so quiet room noise isn't boosted.
// The model and its scratch buffers live on the voice worker, never the audio callback.
struct CaptureFilter {
    speech: f32,
    model: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    residual_gain: f32,
    previous: f32,
    high_pass: f32,
}

impl Default for CaptureFilter {
    fn default() -> Self {
        Self { speech:0.0, model: None, residual_gain: 1.0, previous: 0.0, high_pass: 0.0 }
    }
}

impl CaptureFilter {
    fn process(&mut self, mut frame: MicPcm, suppress: bool, gain: u32, detect: bool) -> Pcm {
        self.speech = 0.0;
        if suppress || detect {
            let model = self.model.get_or_insert_with(nnnoiseless::DenoiseState::new);
            let mut input = [0.0; MODEL_FRAME];
            let mut clean = [0.0; MODEL_FRAME];
            for chunk in frame.chunks_exact_mut(MODEL_FRAME) {
                for (out, &sample) in input.iter_mut().zip(chunk.iter()) {
                    *out = sample * 32767.0;
                }
                let speech = model.process_frame(&mut clean, &input);
                self.speech = self.speech.max(speech);
                if !suppress { continue; }
                // Taper residual noise between words, not a hard gate. Open quickly
                // for speech and close slowly enough to keep word endings intact.
                let target = 0.24 + 0.76 * ((speech - 0.08) / 0.36).clamp(0.0, 1.0);
                let speed = if target > self.residual_gain { 0.90 } else { 0.10 };
                self.residual_gain += (target - self.residual_gain) * speed;
                for (out, sample) in chunk.iter_mut().zip(clean) {
                    *out = sample * self.residual_gain / 32767.0;
                }
            }
        } else {
            self.model = None;
            self.residual_gain = 1.0;
        }
        // 48 kHz capture becomes the existing 16 kHz, 20 ms network frame.
        let ratio = (MIC_RATE / RATE) as usize;
        std::array::from_fn(|i| {
            let sample = frame[i*ratio..(i+1)*ratio].iter().sum::<f32>() / ratio as f32;
            self.high_pass = sample - self.previous + 0.98 * self.high_pass;
            self.previous = sample;
            boosted(self.high_pass, gain)
        })
    }
}

fn encode_frame(pcm: &Pcm, encoder: Option<&mut OpusEncoder>) -> Vec<u8> {
    let mut frame = Vec::with_capacity(WIRE + MAX_OPUS_VOICE + 1);
    frame.push(MARKER);
    frame.extend(pcm.chunks_exact(2).map(|p| compand((p[0] + p[1]) * 0.5)));
    if let Some(codec) = encoder {
        let mut packet = [0; MAX_OPUS_VOICE];
        if let Ok(n) = codec.encode(pcm, SAMPLES, &mut packet) && n > 0 {
            frame.push(OPUS_VOICE_MARKER);
            frame.extend_from_slice(&packet[..n]);
        }
    }
    frame
}

fn legacy_pcm(frame: &[u8]) -> Pcm {
    std::array::from_fn(|i| {
        let a = expand(frame[1 + i / 2]);
        if i % 2 == 0 { a } else { (a + expand(frame[(2 + i / 2).min(WIRE - 1)])) * 0.5 }
    })
}

/// Independent decoder history for each speaker, never on a device callback.
#[derive(Default)]
struct Decoders(HashMap<u32, (OpusDecoder, Instant, Option<u32>)>);

impl Decoders {
    /// The audio of an 8 kHz frame, a dual one (8 kHz and Opus), or a compact one (Opus alone,
    /// from a server that agreed to it). Opus that does not decode falls back to the 8 kHz part
    /// when the frame has one, and is otherwise lost.
    fn frame(&mut self, id: u32, seq: u32, frame: &[u8], now: Instant) -> Option<Pcm> {
        let (legacy, packet) = match frame.first() {
            Some(&MARKER) if frame.len() == WIRE => { self.0.remove(&id); return Some(legacy_pcm(frame)); }
            Some(&MARKER) => voice_extension(frame).map(|(legacy, packet)| (Some(legacy), packet))?,
            _ => (None, compact_voice(frame)?),
        };
        self.0.retain(|_, (_, last, _)| now.saturating_duration_since(*last) < Duration::from_millis(320));
        if !self.0.contains_key(&id) && self.0.len() < MAX_SPEAKERS && let Ok(codec) = OpusDecoder::new(RATE as i32, 1) {
            self.0.insert(id,(codec,now,None));
        }
        if let Some((codec,last,prev)) = self.0.get_mut(&id) {
            let delta = prev.map_or(1, |n| seq.wrapping_sub(n));
            if delta == 0 || delta >= 1 << 31 { return None; }
            let mut pcm = [0.0; SAMPLES];
            if delta == 2 { let _ = codec.decode(&[], SAMPLES, &mut pcm); }
            if delta > 2 { let _ = codec.reset_state(); }
            *last = now; *prev = Some(seq);
            if codec.decode(packet, SAMPLES, &mut pcm).ok() == Some(SAMPLES) {
                return Some(pcm.map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 }));
            }
            let _ = codec.reset_state();
        }
        legacy.map(legacy_pcm)
    }
}

/// Playback gain per remote speaker, after decoding and before mixing.
struct VoiceLevel { gain: f32 }

impl Default for VoiceLevel {
    fn default() -> Self { Self { gain: 1.0 } }
}

impl VoiceLevel {
    fn frame(&mut self, pcm: &mut [f32; SAMPLES]) {
        const TARGET: f32 = 0.11;
        const MAX_GAIN: f32 = 16.0;
        let (energy, peak) = pcm.iter().fold((0.0_f32, 0.0_f32), |(energy, peak), &x|
            (energy + x*x, peak.max(x.abs())));
        let rms = (energy / SAMPLES as f32).sqrt();
        // Do not boost digital silence or sub-threshold background hiss.
        if rms < 0.0015 || peak < 0.003 { return; }
        // Upward leveling only: already strong material keeps its dynamics.
        // The first sample of a loud frame must not inherit a quiet frame's boost.
        let ceiling = (0.64 / peak).clamp(1.0, MAX_GAIN);
        let wanted = (TARGET / rms).clamp(1.0, ceiling);
        let from = self.gain.min(wanted);
        self.gain = from + (wanted - from) * 0.27;
        for (i, x) in pcm.iter_mut().enumerate() {
            *x *= from + (self.gain - from) * ((i + 1) as f32 / SAMPLES as f32);
        }
    }
}

struct Talker {
    seq: u32,
    last: Instant,
    samples: VecDeque<f32>,
    playing: bool,
    level: VoiceLevel,
    fx: crate::voice_fx::VoiceFx,
}

#[derive(Default)]
struct Mixer(HashMap<u32, Talker>);

impl Mixer {
    #[cfg(test)]
    fn push(&mut self, id: u32, seq: u32, arrived: Instant, frame: &[u8], now: Instant) {
        if frame.len() == WIRE && frame[0] == MARKER { self.push_pcm(id,seq,arrived,legacy_pcm(frame),now,None); }
    }

    /// `effect`: how the frame is heard ([`crate::voice_fx`]), put on after leveling.
    fn push_pcm(&mut self, id: u32, seq: u32, arrived: Instant, mut pcm: Pcm, now: Instant, effect: Option<VoiceEffect>) {
        if now.saturating_duration_since(arrived) > STALE { return; }
        self.0.retain(|_, t| now.saturating_duration_since(t.last) < Duration::from_millis(320));
        if !self.0.contains_key(&id) && self.0.len() >= MAX_SPEAKERS { return; }
        let t = self.0.entry(id).or_insert_with(|| Talker {
            seq: seq.wrapping_sub(1), last: arrived, samples: VecDeque::with_capacity(4*SAMPLES), playing: false, level: VoiceLevel::default(),
            fx: Default::default(),
        });
        let delta = seq.wrapping_sub(t.seq);
        if delta == 0 || delta >= 1 << 31 { return; }
        if delta > 10 { t.samples.clear(); t.playing = false; t.level = VoiceLevel::default(); }
        t.seq = seq;
        t.last = arrived;
        while t.samples.len() > 3*SAMPLES { t.samples.pop_front(); }
        t.level.frame(&mut pcm);
        t.fx.frame(effect, &mut pcm);
        t.samples.extend(pcm);
        MIXED.fetch_add(1, Ordering::Relaxed);
    }
    fn next(&mut self, now: Instant) -> f32 {
        let mut sample = 0.0;
        let mut count: usize = 0;
        for t in self.0.values_mut() {
            if now.saturating_duration_since(t.last) > STALE { t.samples.clear(); t.playing = false; continue; }
            if t.samples.len() >= 2*SAMPLES || now.saturating_duration_since(t.last) >= Duration::from_millis(45) {
                t.playing = true;
            }
            if t.playing {
                if let Some(x) = t.samples.pop_front() { sample += x; count += 1; }
                else { t.playing = false; }
            }
        }
        0.8 * sample / (count.max(1) as f32).sqrt()
    }
}

fn mic(send: SyncSender<Capture>, gate: Arc<AtomicU32>, status: Arc<AtomicU8>) -> Option<cpal::Stream> {
    let device = crate::microphones::device()?;
    let supported = device.default_input_config().ok()?;
    let config = supported.config();
    let ch = usize::from(config.channels);
    let rate = config.sample_rate;
    if ch == 0 || rate < 8000 { return None; }
    fn build<T: SizedSample>(device: &cpal::Device, config: &cpal::StreamConfig,
        ch: usize, rate: u32, send: SyncSender<Capture>, gate: Arc<AtomicU32>, status: Arc<AtomicU8>) -> Option<cpal::Stream>
    where f32: FromSample<T> {
        let mut stamp = 0;
        let mut enc = Resampler::new();
        let mut channel = 0;
        let mut levels = vec![0.0_f32; ch];
        device.build_input_stream(config, move |buf: &[T], _| {
            let permission = gate.load(Ordering::Acquire);
            if stamp != permission { stamp = permission; enc = Resampler::new(); }
            if permission == 0 || !crate::controller::foreground() { enc = Resampler::new(); return; }
            if ch > 1 {
                levels.fill(0.0);
                for channels in buf.chunks_exact(ch) {
                    for (sum, x) in levels.iter_mut().zip(channels) {
                        let x = f32::from_sample(*x);
                        if x.is_finite() { *sum += x.clamp(-1.0, 1.0).powi(2); }
                    }
                }
                for i in 0..ch { if levels[i] > 2.0 * levels[channel] { channel = i; } }
            }
            for channels in buf.chunks_exact(ch) {
                let mono = f32::from_sample(channels[channel]);
                if let Some(frame) = enc.push(mono, rate) {
                    CAPTURED.fetch_add(1, Ordering::Relaxed);
                    let _ = send.try_send((permission, Instant::now(), frame));
                }
            }
        }, move |_| {
            status.store(2, Ordering::Release);
            MIC_ERRORS.fetch_add(1, Ordering::Relaxed);
        }, None).ok()
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, &config, ch, rate, send, gate, status),
        SampleFormat::I16 => build::<i16>(&device, &config, ch, rate, send, gate, status),
        SampleFormat::U16 => build::<u16>(&device, &config, ch, rate, send, gate, status),
        SampleFormat::I32 => build::<i32>(&device, &config, ch, rate, send, gate, status),
        _ => None,
    }?;
    stream.play().ok()?;
    Some(stream)
}

/// The mixer for one audio call: at once or not at all, since the audio thread
/// never waits. A poisoned lock (a panic elsewhere while it was held) is taken
/// all the same: it stays poisoned for the rest of the session, and must not
/// silence every call after it.
fn mixer_now(shared: &Mutex<Mixer>) -> Option<std::sync::MutexGuard<'_, Mixer>> {
    match shared.try_lock() {
        Ok(mix) => Some(mix),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

fn speakers(shared: Arc<Mutex<Mixer>>, status: Arc<AtomicU8>) -> Option<cpal::Stream> {
    let device = cpal::default_host().default_output_device()?;
    let supported = device.default_output_config().ok()?;
    let config = supported.config();
    let ch = usize::from(config.channels);
    let rate = config.sample_rate;
    if ch == 0 || rate < 8000 { return None; }
    fn build<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig,
        ch: usize, rate: u32, shared: Arc<Mutex<Mixer>>, status: Arc<AtomicU8>) -> Option<cpal::Stream> {
        let mut phase = rate;
        let mut current = 0.0;
        device.build_output_stream(config, move |buf: &mut [T], _| {
            let mut mix = mixer_now(&shared);
            let mut audible = false;
            let gain = OUTPUT_GAIN.load(Ordering::Relaxed);
            let now = Instant::now();
            for channels in buf.chunks_mut(ch) {
                while phase >= rate {
                    phase -= rate;
                    current = mix.as_mut().map_or(0.0, |m| m.next(now));
                }
                phase += RATE;
                let out = if mix.is_some() { boosted(current, gain) } else { 0.0 };
                audible |= out.abs() >= 0.001;
                channels.fill(T::from_sample(out));
            }
            if audible { AUDIBLE_CALLBACKS.fetch_add(1, Ordering::Relaxed); }
        }, move |_| { status.store(2, Ordering::Release); }, None).ok()
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, &config, ch, rate, shared, status),
        SampleFormat::I16 => build::<i16>(&device, &config, ch, rate, shared, status),
        SampleFormat::U16 => build::<u16>(&device, &config, ch, rate, shared, status),
        SampleFormat::I32 => build::<i32>(&device, &config, ch, rate, shared, status),
        _ => None,
    }?;
    stream.play().ok()?;
    Some(stream)
}

impl Audio {
    fn new() -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let capture = Arc::new(AtomicU32::new(0));
        let lease = Arc::new(Mutex::new(None::<Instant>));
        let input = Arc::new(AtomicU8::new(0));
        let output = Arc::new(AtomicU8::new(0));
        let (send, captured) = mpsc::sync_channel::<Capture>(8);
        let (wire, heard) = mpsc::sync_channel::<Encoded>(8);
        let (play, inbound) = mpsc::sync_channel::<Play>(32);
        let (stopped, gate, active, ins, outs) = (stop.clone(), capture.clone(), lease.clone(), input.clone(), output.clone());
        let worker = thread::Builder::new().name("sixm-voice".into()).spawn(move || {
            let mixer = Arc::new(Mutex::new(Mixer::default()));
            let _out = speakers(mixer.clone(), outs.clone());
            outs.store(if _out.is_some() { 1 } else { 2 }, Ordering::Release);
            let mut stream = None;
            let mut attempted = false;
            let mut codec = None;
            let mut decoders = Decoders::default();
            let mut mic_level = VoiceLevel::default();
            let mut capture_filter = CaptureFilter::default();
            let mut speech = SpeechGate::default();
            let mut epoch = 0;
            while !stopped.load(Ordering::Acquire) {
                let now = Instant::now();
                // Invalidate even when focus changes between two game ticks.
                // No Windows call under the lease lock.
                let focused = gate.load(Ordering::Acquire) != 0 && crate::controller::foreground();
                let permission = if let Ok(mut lease) = active.lock() {
                    if !focused || lease.is_none_or(|until| now > until) {
                        *lease = None;
                        gate.store(0, Ordering::Release);
                    }
                    gate.load(Ordering::Acquire)
                } else { 0 };
                let wanted = permission != 0;
                if epoch_of(permission) != epoch || (!wanted && attempted) {
                    epoch = epoch_of(permission);
                    speech = SpeechGate::default();
                    capture_filter = CaptureFilter::default();
                    mic_level = VoiceLevel::default();
                    codec = None;
                }
                if wanted && (!attempted || (stream.is_some() && codec.is_none())) {
                    codec = OpusEncoder::new(RATE as i32, 1, Application::Voip).ok();
                    if let Some(c) = &mut codec { c.bitrate_bps = 24_000; }
                }
                if wanted && !attempted {
                    attempted = true;
                    stream = mic(send.clone(), gate.clone(), ins.clone());
                    if stream.is_some() { MIC_OPENED.fetch_add(1, Ordering::Relaxed); }
                    else { MIC_ERRORS.fetch_add(1, Ordering::Relaxed); }
                    ins.store(if stream.is_some() { 1 } else { 2 }, Ordering::Release);
                } else if !wanted && attempted {
                    speech = SpeechGate::default();
                    drop(stream.take());
                    attempted = false;
                    ins.store(0, Ordering::Release);
                }
                for (stamp, at, frame) in captured.try_iter().take(8) {
                    if wanted && epoch_of(stamp) == epoch && now.saturating_duration_since(at) <= HOLD {
                        let mut pcm = capture_filter.process(frame, NOISE_SUPPRESSION.load(Ordering::Relaxed), MIC_GAIN.load(Ordering::Relaxed), stamp & AUTO != 0);
                        mic_level.frame(&mut pcm);
                        speech.feed(at, pcm, capture_filter.speech, stamp, |time, samples| {
                            let enc = if crate::resources::wideband_voice() { codec.as_mut() } else { None };
                            let _ = wire.try_send((epoch, time, encode_frame(&samples, enc)));
                        });
                    }
                }
                for (id, seq, frame, at, effect) in inbound.try_iter().take(8) {
                    if now.saturating_duration_since(at) <= STALE
                        && let Some(pcm) = decoders.frame(id,seq,&frame,now) {
                        let effect = effect.filter(|_| EFFECTS.load(Ordering::Relaxed));
                        // A panic elsewhere leaves this lock poisoned for good: after
                        // it, every player would be silent until a restart.
                        mixer.lock().unwrap_or_else(|e| e.into_inner()).push_pcm(id,seq,at,pcm,now,effect);
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            gate.store(0, Ordering::Release);
        })?;
        Ok(Self { epoch:0, mode:0, budget:Budget::default(), warned:false, last_tx:None, stop, capture, lease, input, output, play, heard, announced:false, worker })
    }
}

fn load_preferences(data: &Path) -> io::Result<Preferences> {
    match std::fs::read(data.join(PREF_FILE)) {
        Ok(bytes) => {
            let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
            decode_saved(&v).ok_or_else(||io::Error::new(ErrorKind::InvalidData,"invalid voice settings"))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {
            Ok(Preferences { enabled: !data.join(OFF_FILE).try_exists()?, ..Preferences::default() })
        }
        Err(err) => Err(err),
    }
}

fn save_preferences(data: &Path, p: Preferences) -> io::Result<()> {
    std::fs::create_dir_all(data)?;
    let staging = data.join(format!("voice-settings-{}.tmp", std::process::id()));
    std::fs::write(&staging, serde_json::to_vec(&encode(p)).map_err(io::Error::other)?)?;
    std::fs::rename(&staging, data.join(PREF_FILE))
}

pub fn start(m: &Mod) {
    let p = load_preferences(&m.data_dir()).unwrap_or_else(|err| {
        m.log(&format!("FasterMP voice: could not read preference; starting disabled: {err}"));
        Preferences { enabled:false, ..Preferences::default() }
    });
    apply(p);
}

pub fn stop() {
    clear_badge();
    SENDING.store(false, Ordering::Release);
    RADIO_OPEN.store(false, Ordering::Release);
    RADIO2_OPEN.store(false, Ordering::Release);
    let old = AUDIO.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(a) = old {
        a.capture.store(0, Ordering::Release);
        a.stop.store(true, Ordering::Release);
        let _ = a.worker.join();
    }
}

pub fn tick(m: &Mod, client: Option<&Client>) {
    let mut guard = DIAG.lock().unwrap_or_else(|e| e.into_inner());
    let diagnostic = guard.as_mut();
    match diagnostic {
        Some(d) => {
            let now = Instant::now();
            let output = voice_tick(m, client, Some(&mut d.ticks));
            if let Some(line) = d.report(now, client.is_some_and(Client::joined), output) {
                m.log(&line);
                if let Some(c) = client.filter(|c| c.joined()) {
                    c.emit("sixm:stats", vec![line.into()]);
                }
            }
            if now >= d.until { *guard = None; }
        }
        None => { drop(guard); voice_tick(m, client, None); }
    }
}

/// Whether a held talk key belongs to a menu, page or console: held while one
/// was open, it doesn't open the microphone after it either, until it is let
/// go and pressed again. `was`: what this said last time.
fn still_the_uis(key: bool, ui: bool, was: bool) -> bool {
    key && (ui || was)
}

#[test]
fn a_talk_key_held_over_a_menu_has_to_be_pressed_again() {
    let mut was = false;
    for (key, ui, want) in [
        (true, false, false), // talking
        (true, true, true),   // a menu opens
        (true, false, true),  // closed, the button still down, however long
        (true, false, true),
        (false, false, false), // let go
        (true, false, false),  // pressed again: talking
    ] {
        was = still_the_uis(key, ui, was);
        assert_eq!(was, want);
    }
}

fn voice_tick(m: &Mod, client: Option<&Client>, mut counts: Option<&mut TickCounts>) -> u8 {
    let Some(c) = client.filter(|c| ENABLED.load(Ordering::Acquire) && c.joined() && crate::resources::voice_running()) else {
        crate::keys::hot_toggle(m, false);
        if let Some(c) = client { drop(c.take_voice()); }
        stop();
        return 0;
    };
    let now = Instant::now();
    static TALKING: AtomicBool = AtomicBool::new(false);
    let key = crate::keys::talk_held(m, TALKING.load(Ordering::Relaxed));
    TALKING.store(key, Ordering::Relaxed);
    let front = crate::controller::foreground();
    let ui = crate::console::is_open() || crate::resources::holding_input()
        || crate::menu::is_open() || crate::nui::captures_game_input();
    static WITH_UI: AtomicBool = AtomicBool::new(false);
    let with_ui = still_the_uis(key, ui, WITH_UI.load(Ordering::Relaxed));
    WITH_UI.store(with_ui, Ordering::Relaxed);
    if crate::keys::hot_toggle(m, !ui && front)
        && let Err(err) = switch(m, None) {
        crate::ui::notify(m, &err, 4000);
    }
    let hot = HOT.load(Ordering::Acquire);
    let visible = indicator(front, hot, m);
    static RADIO_KEY: AtomicBool = AtomicBool::new(false);
    let radio_key = crate::keys::radio_held(m, RADIO_KEY.load(Ordering::Relaxed));
    RADIO_KEY.store(radio_key, Ordering::Relaxed);
    static RADIO_WITH_UI: AtomicBool = AtomicBool::new(false);
    let radio_with_ui = still_the_uis(radio_key, ui, RADIO_WITH_UI.load(Ordering::Relaxed));
    RADIO_WITH_UI.store(radio_with_ui, Ordering::Relaxed);
    static RADIO2_KEY: AtomicBool = AtomicBool::new(false);
    let radio2_key = crate::keys::radio2_held(m, RADIO2_KEY.load(Ordering::Relaxed));
    RADIO2_KEY.store(radio2_key, Ordering::Relaxed);
    static RADIO2_WITH_UI: AtomicBool = AtomicBool::new(false);
    let radio2_with_ui = still_the_uis(radio2_key, ui, RADIO2_WITH_UI.load(Ordering::Relaxed));
    RADIO2_WITH_UI.store(radio2_with_ui, Ordering::Relaxed);
    let enabled = ENABLED.load(Ordering::Acquire);
    let radio = radio_mode(
        radio_key,
        radio_with_ui,
        RADIO_ARMED.load(Ordering::Acquire) && c.radio_voice(),
        front,
        enabled,
    );
    let mode = want(key, visible, with_ui, front, enabled)
        | radio
        | radio2_mode(
            radio2_key,
            radio2_with_ui,
            RADIO2_ARMED.load(Ordering::Acquire) && c.radio2_voice(),
            front,
            enabled,
            radio,
        );
    let want = mode != 0;
    if let Some(d) = counts.as_deref_mut() {
        d.key += u32::from(key);
        d.focus_block += u32::from(key && !front);
        d.ui_block += u32::from(front && key && with_ui);
        d.talk += u32::from(want);
    }
    let mut lock = AUDIO.lock().unwrap_or_else(|e| e.into_inner());
    if lock.is_none() {
        match Audio::new() {
            Ok(a) => *lock = Some(a),
            Err(_) => {
                ENABLED.store(false, Ordering::Release);
                RADIO_OPEN.store(false, Ordering::Release);
                RADIO2_OPEN.store(false, Ordering::Release);
                m.log("FasterMP voice: no audio worker available");
                return 2;
            }
        }
    }
    let Some(a) = lock.as_mut() else { return 0 };
    if crate::resources::wideband_voice() && !a.announced {
        c.emit("sixm:voice:wideband", Vec::new());
        a.announced = true;
    }
    if hot && !a.warned {
        crate::ui::notify(m, if front && !badge() {
            "Hot mic paused: the in-game indicator is unavailable."
        } else { "Hot mic is on: players near you hear you." }, 5000);
    }
    a.warned = true;
    if let Ok(mut lease) = a.lease.lock() {
        if new_epoch(mode, a.mode, lease.is_none_or(|until| now > until)) {
            a.epoch = (a.epoch + 1) & EPOCH_MASK;
            a.last_tx = None;
        }
        a.mode = mode;
        *lease = want.then_some(now + HOLD);
        a.capture.store(
            if want {
                capture_stamp(a.epoch, mode)
            } else {
                0
            },
            Ordering::Release,
        );
        RADIO_OPEN.store(want && sends_as_radio(mode), Ordering::Release);
        RADIO2_OPEN.store(want && mode & RADIO2 != 0, Ordering::Release);
    } else {
        a.capture.store(0, Ordering::Release);
        RADIO_OPEN.store(false, Ordering::Release);
        RADIO2_OPEN.store(false, Ordering::Release);
        return 0;
    }
    for (epoch, at, frame) in a.heard.try_iter().take(8) {
        if want && epoch == a.epoch && now.saturating_duration_since(at) <= HOLD
            && a.capture.load(Ordering::Acquire) != 0
            && crate::controller::foreground() && a.budget.admit(now) {
            a.last_tx = Some(now);
            if let Some(d) = counts.as_deref_mut() {
                d.tx += 1;
                d.signal += u32::from(frame[1..WIRE].iter().any(|x| x.abs_diff(128) > 10));
            }
            // The epoch changes with either Radio key, so every frame of this one was taken as `a.mode` says.
            if let Some(key) = sent_with(a.mode) {
                match key {
                    VoiceKey::Radio => {
                        c.send_voice_radio(SEQ.fetch_add(1, Ordering::Relaxed), frame)
                    }
                    VoiceKey::Radio2 => {
                        c.send_voice_radio2(SEQ.fetch_add(1, Ordering::Relaxed), frame)
                    }
                }
            } else {
                c.send_voice(SEQ.fetch_add(1, Ordering::Relaxed), frame);
            }
            *SENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
        }
    }
    SENDING.store(a.last_tx.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(100)), Ordering::Release);
    let muted = MUTED.lock().unwrap_or_else(|e| e.into_inner());
    let mut heard = HEARD.lock().unwrap_or_else(|e| e.into_inner());
    for frame in c.take_voice() {
        // A muted player still shows as talking: the list says who it is.
        heard.get_or_insert_with(HashMap::new).insert(frame.0, now);
        let is_muted = muted.as_ref().is_some_and(|m| m.contains(&frame.0));
        let queued = !is_muted && a.play.try_send(frame).is_ok();
        if let Some(d) = counts.as_deref_mut() {
            d.rx += 1;
            d.muted += u32::from(is_muted);
            d.queued += u32::from(queued);
        }
    }
    a.output.load(Ordering::Acquire)
}

/// `Hold N to talk.`, with the key the player chose.
fn how(m: &Mod) -> String {
    if HOT.load(Ordering::Acquire) { return "Hot mic enabled. Look for HOT MIC on screen.".into(); }
    crate::keys::talk_name(m).map_or_else(|| "Choose a talk key in Settings, under Controls.".into(), |k| format!("Hold {k} to talk."))
}

pub fn command(m: &Mod, arg: Option<&str>, id: Option<&str>) -> Result<String, String> {
    match arg {
        Some("hotmic") => switch(m, id),
        Some("diag") => {
            *DIAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Diagnostic::new(Instant::now()));
            Ok(format!("Voice test runs for 30 seconds. Counts go to the server log, not audio. Close F9 and speak. {}", how(m)))
        }
        Some("on") => {
            let p = Preferences { enabled:true, ..preferences() };
            apply(p);
            match save_preferences(&m.data_dir(), p) {
                Ok(()) => Ok(format!("Proximity voice on. Close F9 first. {}", how(m))),
                Err(err) => Err(format!("Voice on for this session, but could not save the preference: {err}")),
            }
        }
        Some("off") => {
            let p = Preferences { enabled:false, ..preferences() };
            apply(p);
            stop();
            match save_preferences(&m.data_dir(), p) {
                Ok(()) => Ok("Voice off. This setting is saved.".into()),
                Err(err) => Err(format!("Voice off for this session, but could not save the preference: {err}")),
            }
        }
        Some(op @ ("mute" | "unmute")) => {
            let id: u32 = id.and_then(|s| s.trim_start_matches('#').parse().ok()).ok_or("voice mute/unmute <player ID>")?;
            set_muted(id, op == "mute");
            Ok(format!("Player #{id} voice {}", if op == "mute" { "muted" } else { "unmuted" }))
        }
        None | Some("status") => {
            let lock = AUDIO.lock().unwrap_or_else(|e| e.into_inner());
            let device = |n| match n { 1 => "ready", 2 => "unavailable", _ => "idle" };
            Ok(lock.as_ref().map_or_else(|| if ENABLED.load(Ordering::Acquire) { "Voice enabled; join a server to use it.".into() }
                else { "Voice off. Turn it on with: voice on".into() }, |a| format!(
                "Voice on (nearby). Mic: {}; output: {}. {}",
                device(a.input.load(Ordering::Acquire)), device(a.output.load(Ordering::Acquire)), how(m))))
        }
        _ => Err("voice [on|off|hotmic [on/off]|status|diag|mute <id>|unmute <id>]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hot_mic_modes() {
        for bits in 0..32 {
            let b = |n: i32| bits & (1 << n) != 0;
            let mode = want(b(0),b(1),b(2),b(3),b(4));
            assert_eq!(mode & AUTO != 0, b(1) && b(3) && b(4));
            assert_eq!(mode & PUSH != 0, b(0) && !b(2) && b(3) && b(4));
        }
    }

    /// The hard rule: the microphone opens for the radio only while the
    /// player holds the key they bound to it. `radio_mode` has no input that
    /// is not the key, the window, the setting or the server's word that the
    /// key is live (and the server's word alone can only arm it); nothing
    /// else sets the bit, and `want` never does.
    #[test]
    fn the_radio_bit_comes_only_from_the_key_held() {
        for bits in 0..32 {
            let b = |n: i32| bits & (1 << n) != 0;
            let (key, ui, armed, front, enabled) = (b(0), b(1), b(2), b(3), b(4));
            let mode = radio_mode(key, ui, armed, front, enabled);
            let open = key && !ui && armed && front && enabled;
            assert_eq!(mode, if open { PUSH | RADIO } else { 0 }, "{bits:05b}");
            if !key {
                assert_eq!(
                    mode & RADIO,
                    0,
                    "armed or not, in front or not: no key, no radio"
                );
            }
            if !armed {
                // A server that never said the player is on a radio channel (an old one, say): the key does nothing.
                assert_eq!(mode, 0);
            }
            // Hot mic, the talk key and everything else `want` weighs cannot open the radio.
            assert_eq!(want(b(0), b(1), b(2), b(3), b(4)) & !(AUTO | PUSH), 0);
        }
    }

    /// `voice.radio_held()` is true exactly when the frames taken now go out as
    /// radio: over every input of `radio_mode`, plus the Talk key and hot mic,
    /// the read follows the `RADIO` bit and nothing else.
    #[test]
    fn the_radio_read_is_true_only_while_frames_go_as_radio() {
        for bits in 0..128 {
            let b = |n: i32| bits & (1 << n) != 0;
            let (radio_key, ui, armed, front, enabled) = (b(0), b(1), b(2), b(3), b(4));
            let (talk_key, hot) = (b(5), b(6));
            let mode = want(talk_key, hot, ui, front, enabled)
                | radio_mode(radio_key, ui, armed, front, enabled);
            let open = radio_key && !ui && armed && front && enabled;
            assert_eq!(sends_as_radio(mode), open, "{bits:07b}");
            assert_eq!(sends_as_radio(mode), mode & RADIO != 0, "{bits:07b}");
            // Not armed, a key held over a menu, the window behind, voice off: false.
            if !armed || ui || !front || !enabled {
                assert!(!sends_as_radio(mode), "{bits:07b}");
            }
            // The Talk key and hot mic alone never read as radio.
            assert!(!sends_as_radio(want(talk_key, hot, ui, front, enabled)));
        }
    }

    #[test]
    fn the_radio_read_clears_when_voice_stops() {
        RADIO_OPEN.store(true, Ordering::Release);
        assert!(radio_open());
        assert_eq!(radio_key(), Some("radio"));
        // The second key reads as itself, and as radio too: `radio_open` is true for either key.
        RADIO2_OPEN.store(true, Ordering::Release);
        assert!(radio_open());
        assert_eq!(radio_key(), Some("radio2"));
        // `voice_tick` calls `stop` when voice is off, not joined or `voice` is not running.
        stop();
        assert!(!radio_open());
        assert_eq!(radio_key(), None);
        // A stale second-key flag says nothing while the radio is not open.
        RADIO2_OPEN.store(true, Ordering::Release);
        assert_eq!(radio_key(), None);
        RADIO2_OPEN.store(false, Ordering::Release);
    }

    /// The hard rule, for two keys: the microphone opens only while a key the player bound is held,
    /// and each radio bit comes only from its own key and its own word from the server. With both
    /// keys held the first one talks, and the second adds nothing: one key per frame, never both.
    #[test]
    fn the_second_radio_bit_comes_only_from_its_key_and_the_first_key_wins() {
        for bits in 0..128 {
            let b = |n: i32| bits & (1 << n) != 0;
            let (key, key2, ui, armed, armed2, front, enabled) =
                (b(0), b(1), b(2), b(3), b(4), b(5), b(6));
            let radio = radio_mode(key, ui, armed, front, enabled);
            let mode = radio | radio2_mode(key2, ui, armed2, front, enabled, radio);
            let ok = !ui && front && enabled;
            let first = key && armed && ok;
            let second = key2 && armed2 && ok && !first;
            let expect = match (first, second) {
                (true, _) => PUSH | RADIO,
                (false, true) => PUSH | RADIO2,
                _ => 0,
            };
            assert_eq!(mode, expect, "{bits:07b}");
            assert!(
                mode & (RADIO | RADIO2) != (RADIO | RADIO2),
                "never both keys on one frame: {bits:07b}"
            );
            if !key && !key2 {
                assert_eq!(mode, 0, "no key held, no microphone: {bits:07b}");
            }
            if !key2 {
                assert_eq!(
                    mode & RADIO2,
                    0,
                    "the second bit needs the second key: {bits:07b}"
                );
            }
            if !armed2 {
                assert_eq!(
                    mode & RADIO2,
                    0,
                    "a server that never said so (an old one): the key does nothing: {bits:07b}"
                );
            }
            // Hot mic, the talk key and everything else `want` weighs cannot set it.
            assert_eq!(want(b(0), b(1), b(2), b(5), b(6)) & !(AUTO | PUSH), 0);
            // What a frame is sent with follows the bits and nothing else.
            assert_eq!(
                sent_with(mode),
                match expect {
                    e if e & RADIO != 0 => Some(VoiceKey::Radio),
                    e if e & RADIO2 != 0 => Some(VoiceKey::Radio2),
                    _ => None,
                },
                "{bits:07b}"
            );
            assert_eq!(
                sends_as_radio(mode),
                expect & (RADIO | RADIO2) != 0,
                "{bits:07b}"
            );
        }
        // Held together: the first one talks, and letting it go hands the frame to the second.
        let both = radio_mode(true, false, true, true, true);
        assert_eq!(
            both | radio2_mode(true, false, true, true, true, both),
            PUSH | RADIO
        );
        assert_eq!(radio2_mode(true, false, true, true, true, 0), PUSH | RADIO2);
        // The first key held with no radio channel does nothing, so the second still talks.
        let none = radio_mode(true, false, false, true, true);
        assert_eq!(
            radio2_mode(true, false, true, true, true, none),
            PUSH | RADIO2
        );
    }

    /// New client with an old server, and old client with a new server (which sends both booleans).
    #[test]
    fn the_second_key_is_armed_only_by_the_servers_second_boolean() {
        use serde_json::json;
        assert_eq!(
            armed_by(&[json!(true)]),
            (true, false),
            "an older server: one boolean, the second key never armed"
        );
        assert_eq!(armed_by(&[json!(false)]), (false, false));
        assert_eq!(armed_by(&[json!(true), json!(true)]), (true, true));
        assert_eq!(
            armed_by(&[json!(false), json!(true)]),
            (false, true),
            "only the second key"
        );
        assert_eq!(armed_by(&[json!(true), json!(false)]), (true, false));
        assert_eq!(armed_by(&[]), (false, false));
        assert_eq!(
            armed_by(&[json!(1), json!("yes")]),
            (false, false),
            "not a boolean is not a yes"
        );
    }

    #[test]
    fn a_frame_is_never_marked_with_the_other_radio_key() {
        let (hot, radio, radio2) = (AUTO, PUSH | RADIO, PUSH | RADIO2);
        // A new epoch, so frames taken before are thrown away, when either key goes down or up,
        // and when one is let go for the other.
        for (was, mode) in [
            (0, radio2),
            (PUSH, radio2),
            (hot, hot | radio2),
            (radio2, PUSH),
            (radio2, 0),
            (radio, radio2),
            (radio2, radio),
            (hot | radio, hot | radio2),
        ] {
            assert!(new_epoch(mode, was, false), "{was:04b} -> {mode:04b}");
        }
        for (was, mode) in [
            (radio2, radio2),
            (hot | radio2, hot | radio2),
            (hot, hot | PUSH),
        ] {
            assert!(!new_epoch(mode, was, false), "{was:04b} -> {mode:04b}");
        }
        // The stamp keeps the second bit apart from the epoch, in the four bits below it.
        for mode in [
            RADIO2,
            PUSH | RADIO2,
            AUTO | PUSH | RADIO2,
            AUTO | PUSH | RADIO | RADIO2,
        ] {
            assert!(mode < 1 << MODE_BITS);
            for epoch in [0, 1, 12345, EPOCH_MASK] {
                let stamp = capture_stamp(epoch, mode);
                assert_eq!(
                    (epoch_of(stamp), stamp & (AUTO | PUSH | RADIO | RADIO2)),
                    (epoch, mode)
                );
            }
        }
        assert_eq!(
            capture_stamp(EPOCH_MASK, AUTO | PUSH | RADIO | RADIO2),
            u32::MAX
        );
        assert_eq!(EPOCH_MASK, u32::MAX >> 4, "the epoch gave a bit up");
        // A frame stamped under one key is not one of the epoch after the other.
        assert_ne!(
            epoch_of(capture_stamp(7, radio)),
            epoch_of(capture_stamp(8, radio2))
        );
    }

    #[test]
    fn a_radio_key_held_over_a_menu_has_to_be_pressed_again() {
        let (mut was, mut opened) = (false, Vec::new());
        for (key, ui) in [
            (true, false),
            (true, true),
            (true, false),
            (true, false),
            (false, false),
            (true, false),
        ] {
            was = still_the_uis(key, ui, was);
            opened.push(radio_mode(key, was, true, true, true) != 0);
        }
        assert_eq!(opened, [true, false, false, false, false, true]);
    }

    #[test]
    fn a_frame_is_never_marked_as_the_other_mode() {
        // A new epoch, so frames taken before are thrown away, when the Radio key goes down or up
        // (also with hot mic on, or the talk key held), and not when only the talk key does.
        let (hot, push, radio) = (AUTO, PUSH, PUSH | RADIO);
        for (was, mode) in [
            (0, radio),
            (push, radio),
            (hot, hot | radio),
            (radio, push),
            (hot | radio, hot | push),
            (radio, 0),
        ] {
            assert!(new_epoch(mode, was, false), "{was:03b} -> {mode:03b}");
        }
        for (was, mode) in [
            (push, push),
            (radio, radio),
            (hot, hot | push),
            (hot | push, hot),
            (hot | radio, hot | radio),
        ] {
            assert!(!new_epoch(mode, was, false), "{was:03b} -> {mode:03b}");
        }
        assert!(new_epoch(push, push, true), "a lease that ran out");
        // The epoch is what a captured frame carries, above the mode it was taken in.
        for mode in [AUTO, PUSH, RADIO, AUTO | PUSH | RADIO] {
            assert!(mode < 1 << MODE_BITS);
            for epoch in [0, 1, 12345, EPOCH_MASK] {
                let stamp = capture_stamp(epoch, mode);
                assert_eq!(
                    (epoch_of(stamp), stamp & (AUTO | PUSH | RADIO)),
                    (epoch, mode)
                );
            }
        }
        // So a frame stamped before the key went down is not one of the epoch after.
        assert_ne!(
            epoch_of(capture_stamp(7, hot)),
            epoch_of(capture_stamp(8, hot | radio))
        );
        assert_eq!(
            capture_stamp(EPOCH_MASK, AUTO | PUSH | RADIO | RADIO2),
            u32::MAX,
            "the epoch fills the stamp above the mode"
        );
    }

    #[test]
    fn nothing_taken_before_the_radio_key_is_sent_as_radio() {
        // Under hot mic the gate keeps up to 5 quiet frames to send ahead of speech. The key
        // starts a new epoch, which starts a new gate; and in a radio epoch the gate holds nothing back.
        let start = Instant::now();
        let mut gate = SpeechGate::default();
        let mut sent = Vec::new();
        for i in 0..8 {
            gate.feed(
                start + Duration::from_millis(i * 20),
                [0.5; SAMPLES],
                0.05,
                PUSH | RADIO | AUTO,
                |at, _| sent.push(at),
            );
        }
        assert_eq!(
            sent,
            (0..8)
                .map(|i| start + Duration::from_millis(i * 20))
                .collect::<Vec<_>>(),
            "each frame goes when taken"
        );
        assert!(gate.pending.is_empty(), "none kept to send later");
    }

    #[test]
    fn a_poisoned_mixer_is_still_heard() {
        let shared = Arc::new(Mutex::new(Mixer::default()));
        // Busy: the audio thread never waits for the game thread.
        let busy = shared.lock().unwrap();
        assert!(mixer_now(&shared).is_none());
        drop(busy);
        assert!(mixer_now(&shared).is_some());
        // A panic under the lock poisons it for good.
        let theirs = shared.clone();
        let _ = thread::spawn(move || {
            let _under = theirs.lock().unwrap();
            panic!("under the mixer, on purpose");
        })
        .join();
        assert!(shared.is_poisoned());
        assert!(
            mixer_now(&shared).is_some(),
            "silenced for the rest of the session"
        );
    }

    #[test]
    fn speech_uses_only_recent_silence_and_hangs_for_twenty_frames() {
        let mut gate = SpeechGate::default();
        let start = Instant::now();
        let mut times = Vec::new();
        for i in 0..=31 {
            let t = start + Duration::from_millis(i*20);
            gate.feed(t, [0.5; SAMPLES], if i == 10 { SPEECH } else { 0.05 }, AUTO,
                |at,_| { assert!(t.duration_since(at) <= HOLD); times.push(at); });
            if i < 10 { assert!(times.is_empty()); }
        }
        assert_eq!(times, (5..=30).map(|i| start + Duration::from_millis(i*20)).collect::<Vec<_>>());
        gate.feed(start+Duration::from_secs(1), [0.;SAMPLES], 0., PUSH|AUTO, |at,_| times.push(at));
        assert_eq!(times.len(),27); // the 620 ms frame is stale
        let mut rate = Budget::default();
        for _ in 0..60 { assert!(rate.admit(start)); }
        assert!(!rate.admit(start+Duration::from_millis(999)));
        assert!(rate.admit(start+Duration::from_secs(1)));
    }

    #[test]
    fn detecting_without_suppression_does_not_change_the_audio() {
        let frame = [0.03; MIC_SAMPLES];
        assert_eq!(CaptureFilter::default().process(frame, false, 100, true),
                   CaptureFilter::default().process(frame, false, 100, false));
    }

    #[test]
    fn diagnostic_reports_window_deltas() {
        let now = Instant::now();
        let mut d = Diagnostic::new(now);
        d.ticks.key = 17;
        d.ticks.ui_block = 7;
        d.ticks.talk = 10;
        d.ticks.tx = 5;
        assert!(d.report(now, true, 1).is_none());
        let line = d.report(now + DIAG_INTERVAL, true, 1).unwrap();
        assert!(line.starts_with("ev=voice_diag "));
        for expected in ["joined=1", "key=17", "ui_block=7", "talk=10", "tx=5", "speaker=1"] {
            assert!(line.split_whitespace().any(|field| field == expected), "{line}");
        }
        let line = d.report(now + DIAG_INTERVAL * 2, false, 0).unwrap();
        assert!(line.split_whitespace().any(|field| field == "key=0"));
    }

    #[test]
    fn voice_defaults_on_and_remembers_explicit_opt_out() -> io::Result<()> {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("sixm-voice-{}-{nonce}", std::process::id()));
        assert_eq!(load_preferences(&dir)?, Preferences::default());
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(OFF_FILE), b"legacy")?;
        assert!(!load_preferences(&dir)?.enabled);
        let old = Preferences { enabled:true, hot_mic:false, noise_suppression:false, mic:125, output:75, effects:false };
        let p = toggled(old,None).unwrap();
        assert!(p.hot_mic);
        assert_eq!(toggled(p,Some("off")).unwrap(), old);
        save_preferences(&dir, p)?;
        assert_eq!(load_preferences(&dir)?, p);
        save_preferences(&dir, Preferences { enabled:false, ..p })?;
        assert!(!load_preferences(&dir)?.enabled);
        std::fs::remove_file(dir.join(OFF_FILE))?;
        std::fs::remove_file(dir.join(PREF_FILE))?;
        std::fs::remove_dir(dir)
    }

    #[test]
    fn gain_raises_dialogue_but_bounds_peaks_and_keeps_silence() {
        assert!(decode(&serde_json::json!({"enabled":true,"mic":175,"output":100})).is_none());
        assert!(decode(&serde_json::json!({"enabled":true,"mic":100,"output":175})).is_none());
        assert!(decode(&serde_json::json!({"enabled":true,"mic":250,"output":-1})).is_none());
        assert!((boosted(0.05, 250) - 0.125).abs() < 0.0001);
        assert_eq!(boosted(0.0, 400), 0.0);
        assert_eq!(boosted(0.7, 0), 0.0);
        assert!(boosted(1.0, 400) < 0.98);
        assert!(boosted(-1.0, 400) > -0.98);
        assert!(boosted(0.9, 400) > boosted(0.8, 400));
    }

    #[test]
    fn exact_20ms_companded_frames_fit_the_relay() {
        let mut enc = Resampler::new();
        let mut frames = Vec::new();
        for _ in 0..960 { if let Some(frame) = enc.push(0.3, 48000) { frames.push(frame); } }
        assert_eq!(frames.len(), 1);
        let pcm = CaptureFilter::default().process(frames[0], false, 100, false);
        let bytes=encode_frame(&pcm,None);
        assert_eq!(bytes[0], MARKER);
        assert_eq!(bytes.len(), WIRE);
        assert_eq!(expand(compand(0.0)), 0.0);
        assert!(bytes[1] > 128);
        assert!(WIRE < 400);
    }

    #[test]
    fn capture_keeps_cadence_at_common_device_rates() {
        for rate in [8000, 16000, 44100, 48000, 96000] {
            let mut capture = Resampler::new();
            let frames = (0..(rate / 5)).filter_map(|_| capture.push(0.0, rate)).count();
            assert_eq!(frames, 10, "device rate {rate}");
        }
    }

    #[test]
    fn new_connection_does_not_mute_previous_sessions_number() {
        set_muted(7, true);
        set_muted(3, true);
        assert_eq!(mutes(), [3, 7]);
        set_muted(3, false);
        assert_eq!(mutes(), [7]);
        new_session();
        assert!(mutes().is_empty());
    }

    #[test]
    fn legacy_preferences_enable_suppression_without_changing_levels() {
        let old = serde_json::json!({"enabled": false, "mic": 125, "output": 125});
        assert_eq!(decode_saved(&old), Some(Preferences {
            enabled: false, hot_mic:false, noise_suppression: true, mic: 125, output: 125, effects: true
        }));
    }

    #[test]
    fn radio_and_phone_sound_is_on_unless_turned_off() {
        assert!(Preferences::default().effects);
        let off = serde_json::json!({"enabled": true, "mic": 100, "output": 100, "effects": false});
        assert_eq!(decode(&off).map(|p| p.effects), Some(false));
        assert_eq!(decode(&encode(Preferences { effects: false, ..Preferences::default() })), decode(&off));
        assert!(decode(&serde_json::json!({"enabled": true, "mic": 100, "output": 100, "effects": "no"})).is_none());
    }

    #[test]
    fn a_frame_heard_over_the_radio_is_mixed_with_its_sound() {
        let now = Instant::now();
        let voice: Pcm = std::array::from_fn(|i| 0.2 * (i as f32 * 0.05).sin());
        let (mut plain, mut radio) = (Mixer::default(), Mixer::default());
        plain.push_pcm(1, 1, now, voice, now, None);
        radio.push_pcm(1, 1, now, voice, now, Some(VoiceEffect::Radio));
        let samples = |m: &Mixer| m.0[&1].samples.iter().copied().collect::<Vec<f32>>();
        assert_ne!(samples(&plain), samples(&radio));
        // Plain is only leveled; the same talker going plain again starts clean.
        radio.push_pcm(1, 2, now, voice, now, None);
        assert_eq!(samples(&radio)[SAMPLES..], samples(&plain)[..]);
    }

    #[test]
    fn levels_saved_above_the_limits_are_lowered_not_refused() {
        // The old defaults (250%, 150%) and maximums (400%, 200%): voice stays on, at the most allowed.
        for (mic, output) in [(250, 150), (400, 200)] {
            let old = serde_json::json!({"enabled": true, "mic": mic, "output": output});
            assert_eq!(decode_saved(&old).map(|p| (p.enabled, p.mic, p.output)), Some((true, 150, 150)));
            assert!(output == 150 || decode(&old).is_none(), "the Settings page may not save it");
        }
        assert!(decode(&serde_json::json!({"enabled": true, "mic": 250, "output": 100})).is_none());
        assert_eq!((Preferences::default().mic, Preferences::default().output), (100, 100));
    }

    #[test]
    fn a_broken_voice_file_is_not_fixed_up_and_leaves_hot_mic_off() {
        // Levels no build ever saved: too low, too high, or off the 25% steps.
        for (mic, output) in [(10, 100), (425, 100), (260, 100), (100, 225), (100, 110)] {
            let broken = serde_json::json!({"enabled": true, "hotMic": true, "mic": mic, "output": output});
            assert_eq!(decode_saved(&broken), None, "mic {mic}, output {output}");
        }
        // A file from before the lower limits, hot mic and all, still loads.
        let old = serde_json::json!({"enabled": true, "hotMic": true, "mic": 400, "output": 200});
        assert_eq!(decode_saved(&old).map(|p| (p.hot_mic, p.mic, p.output)), Some((true, 150, 150)));
        // And a file that fails to load starts voice off.
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("sixm-voice-broken-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(PREF_FILE), br#"{"enabled":true,"hotMic":true,"mic":260,"output":100}"#).unwrap();
        assert!(load_preferences(&dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn suppression_reduces_background_before_mic_boost() {
        let mut seed = 12345_u32;
        let mut total_clean = 0.0_f32;
        let mut total_raw = 0.0_f32;
        let (mut denoise, mut bypass) = (CaptureFilter::default(), CaptureFilter::default());
        for frame_no in 0..75 {
            let noise = std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as f32 / u32::MAX as f32 - 0.5) * 0.025
            });
            let clean = denoise.process(noise, true, 250, true);
            let raw = bypass.process(noise, false, 250, true);
            assert!(clean.iter().all(|x| x.is_finite()));
            if frame_no >= 25 {
                total_clean += clean.iter().map(|x| x*x).sum::<f32>();
                total_raw += raw.iter().map(|x| x*x).sum::<f32>();
            }
        }
        // Require at least 5 dB of suppression, without aiming for silent gaps.
        assert!(total_clean < total_raw * 0.316, "{total_clean} vs {total_raw}");
    }

    #[test]
    fn codec_roundtrip_and_legacy_compatibility() {
        let mut codec=OpusEncoder::new(RATE as i32,1,Application::Voip).unwrap();
        codec.bitrate_bps=24_000;
        let pcm:Pcm=std::array::from_fn(|i| 0.1*(i as f32*0.23).sin());
        let mut decoder=Decoders::default();
        let now=Instant::now();
        let mut decoded=[0.0; SAMPLES];
        for seq in 1..6 {
            let frame=encode_frame(&pcm,Some(&mut codec));
            let (legacy, packet)=voice_extension(&frame).unwrap();
            assert_eq!(legacy,encode_frame(&pcm,None));
            assert!(!packet.is_empty() && frame.len() <= larp_net::proto::MAX_VOICE);
            decoded=decoder.frame(1,seq,&frame,now).unwrap();
        }
        assert!(decoded.iter().any(|x| x.abs()>0.05));
        assert!(decoder.0[&1].2 == Some(5));
    }

    #[test]
    fn compact_frames_decode_and_a_bad_one_is_only_lost() {
        let mut codec=OpusEncoder::new(RATE as i32,1,Application::Voip).unwrap();
        codec.bitrate_bps=24_000;
        let pcm:Pcm=std::array::from_fn(|i| 0.1*(i as f32*0.23).sin());
        let (mut dual, mut compact)=(Decoders::default(), Decoders::default());
        let now=Instant::now();
        for seq in 1..6 {
            let frame=encode_frame(&pcm,Some(&mut codec));
            // What a server sends a game that agreed to compact voice: the same Opus.
            let tail=&frame[WIRE..];
            assert!(tail.len() < 100 && compact_voice(tail).is_some());
            assert_eq!(compact.frame(1,seq,tail,now), dual.frame(1,seq,&frame,now));
        }
        assert!(compact.frame(1,5,&[OPUS_VOICE_MARKER,1],now).is_none(), "a repeat");
        // Opus that does not decode (code 3 with no frame count) has no 8 kHz part to fall back on.
        assert!(compact.frame(1,6,&[OPUS_VOICE_MARKER,0x03],now).is_none());
        assert!(compact.frame(2,1,&[OPUS_VOICE_MARKER,0x03],now).is_none(), "nor from a new talker");
        let mut bad=vec![MARKER; WIRE];
        bad.extend([OPUS_VOICE_MARKER,0x03]);
        assert!(dual.frame(1,6,&bad,now).is_some(), "a dual frame still has its 8 kHz part");
        // No decoder left for a ninth talker: a compact frame is lost, a dual one is heard.
        for id in 10..10+MAX_SPEAKERS as u32 { let _ = compact.frame(id,1,&frame_of(&mut codec,&pcm)[WIRE..],now); }
        assert_eq!(compact.0.len(), MAX_SPEAKERS);
        assert!(compact.frame(99,1,&frame_of(&mut codec,&pcm)[WIRE..],now).is_none());
        assert!(compact.frame(99,1,&frame_of(&mut codec,&pcm),now).is_some());
        // Neither marker, nor a bare marker: nothing.
        assert!(compact.frame(1,7,&[0x63,1,2],now).is_none());
        assert!(compact.frame(1,7,&[OPUS_VOICE_MARKER],now).is_none());
        assert!(compact.frame(1,7,&[],now).is_none());
    }

    fn frame_of(codec: &mut OpusEncoder, pcm: &Pcm) -> Vec<u8> { encode_frame(pcm, Some(codec)) }

    #[test]
    fn receiver_levels_quiet_remote_voice_before_playback() {
        let now = Instant::now();
        let mut mix = Mixer::default();
        let mut data = [compand(0.007); WIRE]; data[0] = MARKER;
        for seq in 1..10 {
            mix.push(1, seq, now, &data, now);
        }
        assert!(mix.next(now) > 0.065);
        let quiet_gain = mix.0[&1].level.gain;
        let mut loud = [compand(0.65); WIRE]; loud[0] = MARKER;
        mix.push(2, 1, now, &loud, now);
        assert_eq!(mix.0[&1].level.gain, quiet_gain);
        assert_eq!(mix.0[&2].level.gain, 1.0);
    }

    #[test]
    fn receiver_does_not_amplify_hiss_or_inherit_gain_on_peaks() {
        let mut level = VoiceLevel { gain:16.0 };
        let mut silence = [0.0; SAMPLES];
        level.frame(&mut silence);
        assert_eq!(silence, [0.0; SAMPLES]);
        let mut noise = [0.0005; SAMPLES];
        level.frame(&mut noise);
        assert_eq!(noise, [0.0005; SAMPLES]);
        let mut loud = [0.7; SAMPLES];
        level.frame(&mut loud);
        assert_eq!(loud, [0.7; SAMPLES]);
        assert!(boosted(loud[0], 200) < 0.98);
    }

    #[test]
    fn mixer_disregards_late_duplicate_and_unrecognized_voice_frames() {
        let mut mix = Mixer::default();
        let now = Instant::now();
        let mut data = [compand(0.5); WIRE]; data[0] = MARKER;
        mix.push(1, 1, now, &data, now);
        mix.push(1, 1, now, &data, now);
        mix.push(2, 1, now, &data[1..], now);
        assert_eq!(mix.0.len(), 1);
        assert_eq!(mix.0[&1].samples.len(), SAMPLES);
        assert_eq!(mix.next(now), 0.0);
        mix.push(1, 2, now, &data, now);
        assert!(mix.next(now) > 0.3);
        assert_eq!(mix.next(now + STALE + Duration::from_millis(1)), 0.0);
    }
}
