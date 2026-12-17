// SPDX-License-Identifier: GPL-3.0-or-later
//! Voice chat for the PS5 player, on the laptop: FasterMP's own voice pipeline
//! (mods/sixm/src/voice.rs: capture, noise suppression, Opus wideband with
//! the 8 kHz fallback, per-speaker decoders and the mixer), unchanged but for
//! where push-to-talk comes from (the PS5's controller or the companion page)
//! and what the laptop plays through (its default mic and speakers, or a
//! headset plugged into it). The server decides who hears whom (range,
//! zones); nothing is recorded.
#![allow(dead_code)]
use cpal::{FromSample, Sample, SampleFormat, SizedSample, traits::{DeviceTrait, HostTrait, StreamTrait}};
use larp_net::{Client, proto::{LEGACY_VOICE_LEN, MAX_OPUS_VOICE, OPUS_VOICE_MARKER, voice_extension}};
use opus_pure::{Application, OpusEncoder, OpusDecoder};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering}, mpsc::{self, Receiver, SyncSender}},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Set when the server's voice resource asks for wideband (`voice.wideband()`).
pub static WIDEBAND: AtomicBool = AtomicBool::new(false);
fn wideband_voice() -> bool { WIDEBAND.load(Ordering::Acquire) }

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
const DEFAULT_MIC: u16 = 250;
const DEFAULT_OUTPUT: u16 = 150;
static NOISE_SUPPRESSION: AtomicBool = AtomicBool::new(true);
static MIC_GAIN: AtomicU32 = AtomicU32::new(DEFAULT_MIC as u32);
static OUTPUT_GAIN: AtomicU32 = AtomicU32::new(DEFAULT_OUTPUT as u32);
type Pcm = [f32; SAMPLES];
type MicPcm = [f32; MIC_SAMPLES];
type Capture = (Instant, MicPcm);
type Encoded = (Instant, Vec<u8>);
type Play = (u32, u32, Arc<[u8]>, Instant);
static CAPTURED: AtomicU32 = AtomicU32::new(0);
static MIC_ERRORS: AtomicU32 = AtomicU32::new(0);
static MIC_OPENED: AtomicU32 = AtomicU32::new(0);
static MIXED: AtomicU32 = AtomicU32::new(0);
static AUDIBLE_CALLBACKS: AtomicU32 = AtomicU32::new(0);
struct Audio {
    stop: Arc<AtomicBool>,
    capture: Arc<AtomicBool>,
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
    model: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    residual_gain: f32,
    previous: f32,
    high_pass: f32,
}

impl Default for CaptureFilter {
    fn default() -> Self {
        Self { model: None, residual_gain: 1.0, previous: 0.0, high_pass: 0.0 }
    }
}

impl CaptureFilter {
    fn process(&mut self, mut frame: MicPcm, suppress: bool, gain: u32) -> Pcm {
        if suppress {
            let model = self.model.get_or_insert_with(nnnoiseless::DenoiseState::new);
            let mut input = [0.0; MODEL_FRAME];
            let mut clean = [0.0; MODEL_FRAME];
            for chunk in frame.chunks_exact_mut(MODEL_FRAME) {
                for (out, &sample) in input.iter_mut().zip(chunk.iter()) {
                    *out = sample * 32767.0;
                }
                let speech = model.process_frame(&mut clean, &input);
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
    fn frame(&mut self, id: u32, seq: u32, frame: &[u8], now: Instant) -> Option<Pcm> {
        if frame.first() != Some(&MARKER) { return None; }
        if frame.len() == WIRE { self.0.remove(&id); return Some(legacy_pcm(frame)); }
        let (legacy, packet) = voice_extension(frame)?;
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
        Some(legacy_pcm(legacy))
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
}

#[derive(Default)]
struct Mixer(HashMap<u32, Talker>);

impl Mixer {
    #[cfg(test)]
    fn push(&mut self, id: u32, seq: u32, arrived: Instant, frame: &[u8], now: Instant) {
        if frame.len() == WIRE && frame[0] == MARKER { self.push_pcm(id,seq,arrived,legacy_pcm(frame),now); }
    }

    fn push_pcm(&mut self, id: u32, seq: u32, arrived: Instant, mut pcm: Pcm, now: Instant) {
        if now.saturating_duration_since(arrived) > STALE { return; }
        self.0.retain(|_, t| now.saturating_duration_since(t.last) < Duration::from_millis(320));
        if !self.0.contains_key(&id) && self.0.len() >= MAX_SPEAKERS { return; }
        let t = self.0.entry(id).or_insert_with(|| Talker {
            seq: seq.wrapping_sub(1), last: arrived, samples: VecDeque::with_capacity(4*SAMPLES), playing: false, level: VoiceLevel::default(),
        });
        let delta = seq.wrapping_sub(t.seq);
        if delta == 0 || delta >= 1 << 31 { return; }
        if delta > 10 { t.samples.clear(); t.playing = false; t.level = VoiceLevel::default(); }
        t.seq = seq;
        t.last = arrived;
        while t.samples.len() > 3*SAMPLES { t.samples.pop_front(); }
        t.level.frame(&mut pcm);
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

fn mic(send: SyncSender<Capture>, gate: Arc<AtomicBool>, status: Arc<AtomicU8>) -> Option<cpal::Stream> {
    let device = cpal::default_host().default_input_device()?;
    let supported = device.default_input_config().ok()?;
    let config = supported.config();
    let ch = usize::from(config.channels);
    let rate = config.sample_rate;
    if ch == 0 || rate < 8000 { return None; }
    fn build<T: SizedSample>(device: &cpal::Device, config: &cpal::StreamConfig,
        ch: usize, rate: u32, send: SyncSender<Capture>, gate: Arc<AtomicBool>, status: Arc<AtomicU8>) -> Option<cpal::Stream>
    where f32: FromSample<T> {
        let mut enc = Resampler::new();
        let mut channel = 0;
        let mut levels = vec![0.0_f32; ch];
        device.build_input_stream(config, move |buf: &[T], _| {
            if !gate.load(Ordering::Acquire) { enc = Resampler::new(); return; }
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
                    let _ = send.try_send((Instant::now(), frame));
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
            let mut mix = shared.try_lock().ok();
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
        let capture = Arc::new(AtomicBool::new(false));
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
            while !stopped.load(Ordering::Acquire) {
                let now = Instant::now();
                let wanted = active.lock().ok().and_then(|lease| *lease).is_some_and(|until| now <= until);
                if wanted && !attempted {
                    attempted = true;
                    codec = OpusEncoder::new(RATE as i32, 1, Application::Voip).ok();
                    if let Some(c) = &mut codec { c.bitrate_bps = 24_000; }
                    mic_level = VoiceLevel::default();
                    capture_filter = CaptureFilter::default();
                    gate.store(true, Ordering::Release);
                    stream = mic(send.clone(), gate.clone(), ins.clone());
                    if stream.is_some() { MIC_OPENED.fetch_add(1, Ordering::Relaxed); }
                    else { MIC_ERRORS.fetch_add(1, Ordering::Relaxed); }
                    ins.store(if stream.is_some() { 1 } else { 2 }, Ordering::Release);
                } else if wanted && stream.is_some() {
                    gate.store(true, Ordering::Release);
                } else if !wanted && attempted {
                    gate.store(false, Ordering::Release);
                    drop(stream.take());
                    attempted = false;
                    ins.store(0, Ordering::Release);
                }
                for (at, frame) in captured.try_iter().take(8) {
                    if wanted && now.saturating_duration_since(at) <= HOLD {
                        let mut pcm = capture_filter.process(frame, NOISE_SUPPRESSION.load(Ordering::Relaxed), MIC_GAIN.load(Ordering::Relaxed));
                        mic_level.frame(&mut pcm);
                        let enc = if wideband_voice() { codec.as_mut() } else { None };
                        let _ = wire.try_send((at, encode_frame(&pcm, enc)));
                    }
                }
                for (id, seq, frame, at) in inbound.try_iter().take(8) {
                    if now.saturating_duration_since(at) <= STALE
                        && let Some(pcm) = decoders.frame(id,seq,&frame,now)
                        && let Ok(mut mix) = mixer.lock() {
                        mix.push_pcm(id,seq,at,pcm,now);
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            gate.store(false, Ordering::Release);
        })?;
        Ok(Self { stop, capture, lease, input, output, play, heard, announced:false, worker })
    }
}


/// The bridge's voice: on while the server runs its voice resource.
pub struct Voice {
    audio: Option<Audio>,
    seq: u32,
    pub sent: u64,
    pub heard: u64,
    pub failed: bool,
}

impl Voice {
    pub fn new() -> Voice {
        Voice { audio: None, seq: 1, sent: 0, heard: 0, failed: false }
    }

    /// Once a tick: `running` (the server has voice), `talk` (push-to-talk held).
    pub fn tick(&mut self, c: &Client, running: bool, talk: bool) {
        if !running || !c.joined() || self.failed {
            drop(c.take_voice());
            if let Some(a) = self.audio.take() {
                a.capture.store(false, Ordering::Release);
                a.stop.store(true, Ordering::Release);
                let _ = a.worker.join();
            }
            return;
        }
        let now = Instant::now();
        if self.audio.is_none() {
            match Audio::new() {
                Ok(a) => self.audio = Some(a),
                Err(e) => { self.failed = true; log!("voice: no audio worker: {e}"); return; }
            }
        }
        let Some(a) = self.audio.as_mut() else { return };
        if wideband_voice() && !a.announced {
            c.emit("sixm:voice:wideband", Vec::new());
            a.announced = true;
        }
        if !talk { a.capture.store(false, Ordering::Release); }
        if let Ok(mut lease) = a.lease.lock() { *lease = talk.then_some(now + HOLD); }
        for (at, frame) in a.heard.try_iter().take(8) {
            if talk && now.saturating_duration_since(at) <= HOLD {
                c.send_voice(self.seq, frame);
                self.seq = self.seq.wrapping_add(1);
                self.sent += 1;
            }
        }
        for frame in c.take_voice() {
            self.heard += 1;
            let _ = a.play.try_send(frame);
        }
    }

    /// The mic and speakers: 0 not opened yet, 1 working, 2 failed.
    pub fn devices(&self) -> (u8, u8) {
        self.audio.as_ref().map_or((0, 0), |a| (a.input.load(Ordering::Acquire), a.output.load(Ordering::Acquire)))
    }
}
