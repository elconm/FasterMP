//! Sounds a server sends as files: `.opus` in a resource's `stream/` folder, played by that
//! resource's client scripts with `sound.play`.
//!
//! The download checked each file whole ([`larp_net::streams::sound`]). It is read and checked
//! again when it is first played, decoded by FasterMP's own Opus decoder and played through the
//! default output, as the server radio is. The game never reads the file.
//!
//! A sound with a place in the world is heard from the camera: quieter with distance, silent past
//! its range, and to the left or right. Without a place it plays as it is, like a menu sound.
//!
//! A player can turn them off (`sounds off`): their game then asks for no sounds when it joins, and
//! none play. At most [`MOST`] play at once, and a resource starts at most [`RATE_MOST`] in
//! [`RATE_SECONDS`] seconds.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use larp_mod_api::Mod;
use larp_net::streams::{Kind, Staged, kind, sound};

const OFF_FILE: &str = "server-sounds-off.txt";
const VOLUME_FILE: &str = "server-sounds-volume.txt";
/// The most sounds that play at once, of every resource.
pub(crate) const MOST: usize = 8;
/// The most sounds a resource starts in [`RATE_SECONDS`].
pub(crate) const RATE_MOST: usize = 10;
pub(crate) const RATE_SECONDS: f64 = 5.0;
/// How far a sound with a place is heard, unless the script says (metres).
pub(crate) const RANGE: f32 = 30.0;
pub(crate) const RANGE_MAX: f32 = 200.0;
/// The most decoded-ready sound files kept at once (bytes of Opus).
const CLIPS_MOST: usize = 128 << 20;

static ON: AtomicBool = AtomicBool::new(true);
/// The player's volume for servers' sounds, 0 to 100.
static VOLUME: AtomicU32 = AtomicU32::new(100);

/// A sound file, checked, as its Opus packets.
pub(crate) struct Clip {
    pub(crate) channels: u8,
    /// Samples (48 kHz) at the start that are not played.
    pub(crate) pre_skip: u16,
    /// Samples (48 kHz) that are played.
    pub(crate) samples: u64,
    pub(crate) packets: Vec<Vec<u8>>,
}

impl Clip {
    fn bytes(&self) -> usize {
        self.packets.iter().map(Vec::len).sum()
    }
}

/// What a script asked of one sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Options {
    /// Where it is in the world; none: it plays as it is, not from a place.
    pub(crate) at: Option<[f32; 3]>,
    pub(crate) range: f32,
    /// 0 to 1.
    pub(crate) volume: f32,
    pub(crate) looped: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            at: None,
            range: RANGE,
            volume: 1.0,
            looped: false,
        }
    }
}

/// Where the player hears from: the camera, and its heading (radians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ear {
    pub(crate) at: [f32; 3],
    pub(crate) heading: f32,
}

/// How loud a sound is in the left and right speakers.
pub(crate) fn gains(ear: Option<Ear>, at: Option<[f32; 3]>, range: f32, volume: f32) -> [f32; 2] {
    let Some(at) = at else {
        return [volume, volume];
    };
    // Nowhere to hear it from yet: it waits silent.
    let Some(ear) = ear else { return [0.0; 2] };
    let d = [at[0] - ear.at[0], at[1] - ear.at[1], at[2] - ear.at[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !(dist < range) {
        return [0.0; 2];
    }
    let near = 1.0 - dist / range;
    let level = volume * near * near;
    // The camera looks along (-sin h, cos h): its right is (cos h, sin h).
    let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let side = if flat > 0.01 {
        (d[0] * ear.heading.cos() + d[1] * ear.heading.sin()) / flat
    } else {
        0.0
    };
    // A sound right beside the player is heard in both ears.
    let side = side.clamp(-1.0, 1.0) * (flat / 3.0).min(1.0);
    let angle = (side + 1.0) * std::f32::consts::FRAC_PI_4;
    let l = (std::f32::consts::SQRT_2 * angle.cos()).clamp(0.0, 1.0);
    let r = (std::f32::consts::SQRT_2 * angle.sin()).clamp(0.0, 1.0);
    [level * l, level * r]
}

/// Whether a resource may start another sound now: at most [`RATE_MOST`] in [`RATE_SECONDS`].
pub(crate) fn allow(starts: &mut VecDeque<f64>, now: f64) -> bool {
    while starts.front().is_some_and(|t| now - t >= RATE_SECONDS) {
        starts.pop_front();
    }
    if starts.len() >= RATE_MOST {
        return false;
    }
    starts.push_back(now);
    true
}

/// The sound files of the resources, and what was read of them.
#[derive(Default)]
struct Library {
    /// resource -> its path under `stream/` -> the checked file in the cache.
    files: BTreeMap<String, BTreeMap<String, PathBuf>>,
    clips: BTreeMap<(String, String), Arc<Clip>>,
    starts: BTreeMap<String, VecDeque<f64>>,
    next: u32,
}

static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);

fn library() -> MutexGuard<'static, Option<Library>> {
    let mut g = LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(Library::default());
    }
    g
}

fn clock() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn key(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches('/')
        .to_ascii_lowercase()
}

/// The sounds among what was staged, and the rest.
pub(crate) fn split(staged: Vec<Staged>) -> (Vec<Staged>, Vec<Staged>) {
    staged
        .into_iter()
        .partition(|s| kind(&s.path) == Some(Kind::Sound))
}

/// Sound files that finished downloading: their resources' scripts may play them.
pub(crate) fn take(m: &Mod, sounds: Vec<Staged>) {
    if sounds.is_empty() {
        return;
    }
    let mut g = library();
    let lib = g.as_mut().expect("library");
    for s in sounds {
        m.log(&format!("sounds: [{}] {} ready", s.resource, s.path));
        let k = key(&s.path);
        lib.clips.remove(&(s.resource.clone(), k.clone()));
        lib.files.entry(s.resource).or_default().insert(k, s.file);
    }
}

/// One sound file, read and checked again.
fn load(file: &std::path::Path) -> Result<Clip, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(Kind::Sound.max() + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("not read: {e}"))?;
    let (summary, packets) = sound::packets(&bytes).map_err(str::to_owned)?;
    Ok(Clip {
        channels: summary.channels,
        pre_skip: summary.pre_skip,
        samples: summary.samples,
        packets,
    })
}

impl Library {
    fn clip(&mut self, owner: &str, path: &str) -> Result<Arc<Clip>, String> {
        let k = (owner.to_owned(), key(path));
        if let Some(c) = self.clips.get(&k) {
            return Ok(c.clone());
        }
        let file = self
            .files
            .get(owner)
            .and_then(|f| f.get(&k.1))
            .ok_or("no such sound of this resource has downloaded")?
            .clone();
        let clip = Arc::new(load(&file)?);
        // Keep what is read within bounds: sounds not playing go first.
        let mut held: usize = self.clips.values().map(|c| c.bytes()).sum();
        if held + clip.bytes() > CLIPS_MOST {
            self.clips.retain(|_, c| Arc::strong_count(c) > 1);
            held = self.clips.values().map(|c| c.bytes()).sum();
            if held + clip.bytes() > CLIPS_MOST {
                return Err("too many sounds are playing to read another".into());
            }
        }
        self.clips.insert(k, clip.clone());
        Ok(clip)
    }
}

/// Whether the player lets servers' sounds play.
pub(crate) fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

fn volume() -> f32 {
    VOLUME.load(Ordering::Relaxed).min(100) as f32 / 100.0
}

fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
    // Asked for at the next join: the server sends no sound to a game that didn't ask.
    larp_net::client::OFFER_SOUNDS.store(on, Ordering::Relaxed);
    if !on {
        player::stop_all();
    }
}

/// Reads the player's setting at load.
pub(crate) fn start(m: &Mod) {
    let env_off = std::env::var("SIXM_SERVER_SOUNDS")
        .is_ok_and(|v| matches!(v.trim(), "0" | "off" | "false"));
    let file_off = m.data_dir().join(OFF_FILE).exists();
    if let Some(v) = std::fs::read_to_string(m.data_dir().join(VOLUME_FILE))
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
    {
        VOLUME.store(v.min(100), Ordering::Relaxed);
    }
    set_enabled(!(env_off || file_off));
    if !enabled() {
        m.log("server sounds: off (sounds on to hear servers' sounds)");
    }
}

/// The mod unloads: the speaker's thread ends first.
pub(crate) fn unload() {
    player::unload();
}

/// `sounds [on|off|status|volume N]`.
pub(crate) fn command(m: &Mod, words: &[&str]) -> Result<String, String> {
    let off = m.data_dir().join(OFF_FILE);
    match words {
        [] | ["status"] => Ok(format!(
            "server sounds: {}, volume {}{}",
            if enabled() { "on" } else { "off" },
            VOLUME.load(Ordering::Relaxed),
            match player::count() {
                0 => String::new(),
                n => format!("; {n} playing"),
            }
        )),
        ["on"] => {
            let _ = std::fs::remove_file(&off);
            set_enabled(true);
            Ok(if crate::net::has_client() {
                "server sounds: on from the next join".into()
            } else {
                "server sounds: on".into()
            })
        }
        ["off"] => {
            std::fs::create_dir_all(m.data_dir())
                .and_then(|()| std::fs::write(&off, "off\n"))
                .map_err(|e| format!("could not keep them off: {e}"))?;
            set_enabled(false);
            Ok("server sounds: off, and kept off".into())
        }
        ["volume", n] => {
            let v: u32 = n
                .parse()
                .ok()
                .filter(|v| *v <= 100)
                .ok_or("sounds volume 0..100")?;
            VOLUME.store(v, Ordering::Relaxed);
            std::fs::create_dir_all(m.data_dir())
                .and_then(|()| std::fs::write(m.data_dir().join(VOLUME_FILE), format!("{v}\n")))
                .map_err(|e| format!("could not keep the volume: {e}"))?;
            Ok(format!("server sounds: volume {v}"))
        }
        _ => Err("sounds [on|off|status|volume 0..100]".into()),
    }
}

fn ear(m: &Mod) -> Option<Ear> {
    let c = crate::world::camera(m)?;
    Some(Ear {
        at: [c.at.x, c.at.y, c.at.z],
        heading: c.heading,
    })
}

/// Plays one of the resource's sound files; its id.
pub(crate) fn play(m: &Mod, owner: &str, path: &str, o: Options) -> Result<u32, String> {
    if !enabled() {
        return Err("the player has servers' sounds off".into());
    }
    if player::count() >= MOST {
        return Err(format!("{MOST} sounds are playing already"));
    }
    let mut g = library();
    let lib = g.as_mut().expect("library");
    // The rate check comes before any file is read, so a script can't make the
    // game's tick read and check files faster than it may start sounds.
    if !allow(lib.starts.entry(owner.to_owned()).or_default(), clock()) {
        return Err(format!(
            "a resource starts at most {RATE_MOST} sounds in {RATE_SECONDS} seconds"
        ));
    }
    let clip = lib.clip(owner, path)?;
    lib.next = lib.next.wrapping_add(1).max(1);
    let id = lib.next;
    drop(g);
    let target = gains(ear(m), o.at, o.range, o.volume * volume());
    player::add(id, owner, clip, o, target)?;
    Ok(id)
}

/// Stops one of the resource's sounds; whether it was playing.
pub(crate) fn stop(owner: &str, id: u32) -> bool {
    player::remove(|v| v.0 == id && v.1 == owner) > 0
}

/// Whether one of the resource's sounds still plays.
pub(crate) fn playing(owner: &str, id: u32) -> bool {
    player::has(id, owner)
}

/// Moves one of the resource's sounds; whether it was playing.
pub(crate) fn place(owner: &str, id: u32, at: [f32; 3]) -> bool {
    player::place(id, owner, at)
}

/// Each tick while on a server: how loud each sound is, from where the camera is now.
pub(crate) fn tick(m: &Mod) {
    if player::count() == 0 {
        return;
    }
    let ear = ear(m);
    let master = volume();
    player::aim(|at, range, vol| gains(ear, at, range, vol * master));
}

/// A resource stopped: its sounds stop and what was read of its files goes.
pub(crate) fn release(owner: &str) {
    player::remove(|v| v.1 == owner);
    let mut g = library();
    let lib = g.as_mut().expect("library");
    lib.clips.retain(|(o, _), _| o != owner);
    lib.starts.remove(owner);
}

/// The player left the server: every sound stops and its files are forgotten.
pub(crate) fn left() {
    player::stop_all();
    *LIBRARY.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(windows)]
mod player {
    //! The sounds that play, decoded on a thread of their own and played through the default
    //! output. The thread goes when nothing has played for a while.
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use opus_pure::OpusDecoder;

    use super::{Clip, Options};

    const RATE: u32 = 48_000;
    /// The longest Opus packet, in samples of one channel.
    const LONGEST: usize = 5760;
    /// How far ahead of the speaker the sounds are mixed (frames): about 50 ms.
    const AHEAD: usize = 2400;
    /// Nothing played for this long: the speaker goes.
    const IDLE: Duration = Duration::from_secs(3);
    /// How fast a sound's loudness follows where it is now (each sample).
    const GLIDE: f32 = 0.002;

    /// One sound playing.
    pub(crate) struct Voice {
        pub(crate) id: u32,
        pub(crate) owner: String,
        clip: Arc<Clip>,
        looped: bool,
        pub(crate) at: Option<[f32; 3]>,
        range: f32,
        volume: f32,
        target: [f32; 2],
        gain: [f32; 2],
        decoder: OpusDecoder,
        /// The next packet to decode.
        next: usize,
        /// Samples still to leave out (the file's pre-skip).
        skip: u64,
        /// Samples still to play in this pass.
        left: u64,
        pcm: Vec<f32>,
        frames: usize,
        read: usize,
        done: bool,
    }

    impl Voice {
        pub(crate) fn new(
            id: u32,
            owner: &str,
            clip: Arc<Clip>,
            o: Options,
            target: [f32; 2],
        ) -> Result<Self, String> {
            let decoder = OpusDecoder::new(RATE as i32, usize::from(clip.channels))
                .map_err(|_| "the sound could not be decoded".to_owned())?;
            let (skip, left) = (u64::from(clip.pre_skip), clip.samples);
            Ok(Voice {
                id,
                owner: owner.to_owned(),
                pcm: vec![0.0; LONGEST * usize::from(clip.channels)],
                clip,
                looped: o.looped,
                at: o.at,
                range: o.range,
                volume: o.volume,
                target,
                gain: target,
                decoder,
                next: 0,
                skip,
                left,
                frames: 0,
                read: 0,
                done: false,
            })
        }

        fn rewind(&mut self) {
            let _ = self.decoder.reset_state();
            self.next = 0;
            self.skip = u64::from(self.clip.pre_skip);
            self.left = self.clip.samples;
            self.frames = 0;
            self.read = 0;
        }

        /// The next sample of each channel (a mono sound gives the same to both); none at the end.
        pub(crate) fn frame(&mut self) -> Option<[f32; 2]> {
            let mut wrapped = false;
            loop {
                if self.done {
                    return None;
                }
                if self.left == 0 {
                    if self.looped && self.clip.samples > 0 && !wrapped {
                        wrapped = true;
                        self.rewind();
                        continue;
                    }
                    self.done = true;
                    return None;
                }
                if self.read < self.frames {
                    let ch = usize::from(self.clip.channels);
                    let i = self.read * ch;
                    self.read += 1;
                    if self.skip > 0 {
                        self.skip -= 1;
                        continue;
                    }
                    self.left -= 1;
                    let l = self.pcm[i];
                    return Some(if ch == 2 {
                        [l, self.pcm[i + 1]]
                    } else {
                        [l, l]
                    });
                }
                let Some(packet) = self.clip.packets.get(self.next) else {
                    // The packets ran out before the file said: it ends there.
                    self.left = 0;
                    continue;
                };
                self.next += 1;
                self.read = 0;
                self.frames = match self.decoder.decode(packet, LONGEST, &mut self.pcm) {
                    Ok(n) => n.min(LONGEST),
                    Err(_) => {
                        // A packet the decoder would not take plays as silence of its length.
                        let n = larp_net::streams::sound::samples(packet)
                            .map_or(0, |n| n as usize)
                            .min(LONGEST);
                        self.pcm.fill(0.0);
                        let _ = self.decoder.reset_state();
                        n
                    }
                };
            }
        }
    }

    /// Every sound playing.
    #[derive(Default)]
    pub(crate) struct Mixer {
        pub(crate) voices: Vec<Voice>,
    }

    impl Mixer {
        /// The next frames of all the sounds together.
        pub(crate) fn mix(&mut self, out: &mut [[f32; 2]]) {
            out.fill([0.0; 2]);
            for v in &mut self.voices {
                let spatial = v.at.is_some();
                for o in out.iter_mut() {
                    let Some(mut s) = v.frame() else { break };
                    if spatial {
                        // A sound with a place comes from one point: its channels are one.
                        let mono = (s[0] + s[1]) * 0.5;
                        s = [mono, mono];
                    }
                    v.gain[0] += (v.target[0] - v.gain[0]) * GLIDE;
                    v.gain[1] += (v.target[1] - v.gain[1]) * GLIDE;
                    o[0] += s[0] * v.gain[0];
                    o[1] += s[1] * v.gain[1];
                }
            }
            self.voices.retain(|v| !v.done);
            for o in out.iter_mut() {
                o[0] = o[0].clamp(-1.0, 1.0);
                o[1] = o[1].clamp(-1.0, 1.0);
            }
        }
    }

    static MIXER: Mutex<Mixer> = Mutex::new(Mixer { voices: Vec::new() });

    fn mixer() -> MutexGuard<'static, Mixer> {
        MIXER.lock().unwrap_or_else(|e| e.into_inner())
    }

    struct Speaker {
        stop: Arc<AtomicBool>,
        worker: JoinHandle<()>,
    }

    static SPEAKER: Mutex<Option<Speaker>> = Mutex::new(None);

    pub(crate) fn count() -> usize {
        mixer().voices.len()
    }

    pub(crate) fn has(id: u32, owner: &str) -> bool {
        mixer()
            .voices
            .iter()
            .any(|v| v.id == id && v.owner == owner)
    }

    pub(crate) fn add(
        id: u32,
        owner: &str,
        clip: Arc<Clip>,
        o: Options,
        target: [f32; 2],
    ) -> Result<(), String> {
        let voice = Voice::new(id, owner, clip, o, target)?;
        mixer().voices.push(voice);
        let mut s = SPEAKER.lock().unwrap_or_else(|e| e.into_inner());
        if s.as_ref().is_none_or(|s| s.worker.is_finished()) {
            if let Some(old) = s.take() {
                let _ = old.worker.join();
            }
            let stop = Arc::new(AtomicBool::new(false));
            let st = stop.clone();
            let worker = thread::Builder::new()
                .name("sixm-server-sounds".into())
                .spawn(move || run(st))
                .map_err(|_| "the sound could not be played".to_owned())?;
            *s = Some(Speaker { stop, worker });
        }
        Ok(())
    }

    /// Stops the sounds that `which` (id, owner) picks; how many.
    pub(crate) fn remove(which: impl Fn((u32, &str)) -> bool) -> usize {
        let mut m = mixer();
        let before = m.voices.len();
        m.voices.retain(|v| !which((v.id, &v.owner)));
        before - m.voices.len()
    }

    pub(crate) fn place(id: u32, owner: &str, at: [f32; 3]) -> bool {
        let mut m = mixer();
        let Some(v) = m.voices.iter_mut().find(|v| v.id == id && v.owner == owner) else {
            return false;
        };
        if v.at.is_none() {
            // A sound without a place stays one: its channels are not made one in the middle.
            return false;
        }
        v.at = Some(at);
        true
    }

    /// Sets how loud each sound should be now, from its place, range and volume.
    pub(crate) fn aim(gains: impl Fn(Option<[f32; 3]>, f32, f32) -> [f32; 2]) {
        for v in &mut mixer().voices {
            v.target = gains(v.at, v.range, v.volume);
        }
    }

    pub(crate) fn stop_all() {
        mixer().voices.clear();
    }

    /// The mod is unloading: its code goes away, so the thread must have ended first.
    pub(crate) fn unload() {
        stop_all();
        if let Some(s) = SPEAKER.lock().unwrap_or_else(|e| e.into_inner()).take() {
            s.stop.store(true, Ordering::Release);
            let _ = s.worker.join();
        }
    }

    fn run(stop: Arc<AtomicBool>) {
        let queue = Arc::new(Mutex::new(VecDeque::<[f32; 2]>::with_capacity(AHEAD * 2)));
        let Some(_stream) = speaker(queue.clone()) else {
            stop_all();
            return;
        };
        let mut last = Instant::now();
        let mut block = vec![[0.0f32; 2]; AHEAD];
        while !stop.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(5));
            let want = AHEAD.saturating_sub(queue.lock().unwrap_or_else(|e| e.into_inner()).len());
            if want == 0 {
                continue;
            }
            let out = &mut block[..want];
            {
                let mut m = mixer();
                if m.voices.is_empty() {
                    if last.elapsed() >= IDLE {
                        return;
                    }
                    out.fill([0.0; 2]);
                } else {
                    last = Instant::now();
                    m.mix(out);
                }
            }
            queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(out.iter().copied());
        }
    }

    fn speaker(queue: Arc<Mutex<VecDeque<[f32; 2]>>>) -> Option<cpal::Stream> {
        let device = cpal::default_host().default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let config = supported.config();
        let ch = usize::from(config.channels);
        let rate = config.sample_rate;
        if ch == 0 || rate < 8000 {
            return None;
        }
        fn build<T: SizedSample + FromSample<f32>>(
            device: &cpal::Device,
            config: &cpal::StreamConfig,
            ch: usize,
            rate: u32,
            queue: Arc<Mutex<VecDeque<[f32; 2]>>>,
        ) -> Option<cpal::Stream> {
            let mut phase = rate;
            let mut current = [0.0f32; 2];
            device
                .build_output_stream(
                    config,
                    move |buf: &mut [T], _| {
                        // Never wait on the mixer: a busy moment plays silence.
                        let mut q = match queue.try_lock() {
                            Ok(q) => Some(q),
                            Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
                            Err(std::sync::TryLockError::WouldBlock) => None,
                        };
                        for out in buf.chunks_mut(ch) {
                            while phase >= rate {
                                phase -= rate;
                                current =
                                    q.as_mut().and_then(|q| q.pop_front()).unwrap_or([0.0; 2]);
                            }
                            phase += RATE;
                            if ch == 1 {
                                out[0] = T::from_sample((current[0] + current[1]) * 0.5);
                            } else {
                                out.fill(T::from_sample(0.0));
                                out[0] = T::from_sample(current[0]);
                                out[1] = T::from_sample(current[1]);
                            }
                        }
                    },
                    |_| {},
                    None,
                )
                .ok()
        }
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, &config, ch, rate, queue),
            SampleFormat::I16 => build::<i16>(&device, &config, ch, rate, queue),
            SampleFormat::U16 => build::<u16>(&device, &config, ch, rate, queue),
            SampleFormat::I32 => build::<i32>(&device, &config, ch, rate, queue),
            _ => None,
        }?;
        stream.play().ok()?;
        Some(stream)
    }
}

#[cfg(not(windows))]
mod player {
    use super::{Clip, Options};
    use std::sync::Arc;
    pub(crate) fn count() -> usize {
        0
    }
    pub(crate) fn has(_: u32, _: &str) -> bool {
        false
    }
    pub(crate) fn add(
        _: u32,
        _: &str,
        _: Arc<Clip>,
        _: Options,
        _: [f32; 2],
    ) -> Result<(), String> {
        Err("sounds play on Windows only".into())
    }
    pub(crate) fn remove(_: impl Fn((u32, &str)) -> bool) -> usize {
        0
    }
    pub(crate) fn place(_: u32, _: &str, _: [f32; 3]) -> bool {
        false
    }
    pub(crate) fn aim(_: impl Fn(Option<[f32; 3]>, f32, f32) -> [f32; 2]) {}
    pub(crate) fn stop_all() {}
    pub(crate) fn unload() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ear() -> Option<Ear> {
        // Looking north (heading 0): the right is +x.
        Some(Ear {
            at: [0.0, 0.0, 0.0],
            heading: 0.0,
        })
    }

    #[test]
    fn a_sound_without_a_place_plays_as_it_is() {
        assert_eq!(gains(None, None, RANGE, 0.5), [0.5, 0.5]);
        assert_eq!(gains(ear(), None, RANGE, 1.0), [1.0, 1.0]);
    }

    #[test]
    fn a_placed_sound_fades_with_distance_and_is_silent_past_its_range() {
        let near = gains(ear(), Some([0.0, 5.0, 0.0]), 30.0, 1.0);
        let far = gains(ear(), Some([0.0, 20.0, 0.0]), 30.0, 1.0);
        assert!(near[0] > far[0] && far[0] > 0.0);
        assert!(
            (near[0] - near[1]).abs() < 1e-5,
            "straight ahead: both ears alike"
        );
        assert_eq!(gains(ear(), Some([0.0, 30.0, 0.0]), 30.0, 1.0), [0.0; 2]);
        assert_eq!(
            gains(ear(), Some([0.0, f32::NAN, 0.0]), 30.0, 1.0),
            [0.0; 2]
        );
        assert_eq!(
            gains(None, Some([0.0, 1.0, 0.0]), 30.0, 1.0),
            [0.0; 2],
            "no camera yet"
        );
    }

    #[test]
    fn a_placed_sound_is_heard_on_its_side() {
        let right = gains(ear(), Some([10.0, 0.0, 0.0]), 30.0, 1.0);
        assert!(right[1] > 0.0 && right[0] < 1e-5, "{right:?}");
        let left = gains(ear(), Some([-10.0, 0.0, 0.0]), 30.0, 1.0);
        assert!(left[0] > 0.0 && left[1] < 1e-5, "{left:?}");
        // Turned to face east (heading -pi/2: forward (1, 0)), the sound to the north is on the left.
        let turned = Some(Ear {
            at: [0.0; 3],
            heading: -std::f32::consts::FRAC_PI_2,
        });
        let north = gains(turned, Some([0.0, 10.0, 0.0]), 30.0, 1.0);
        assert!(north[0] > north[1], "{north:?}");
        for g in right.iter().chain(&left).chain(&north) {
            assert!((0.0..=1.0).contains(g));
        }
    }

    #[test]
    fn a_resource_starts_a_few_sounds_in_a_while() {
        let mut starts = VecDeque::new();
        for i in 0..RATE_MOST {
            assert!(allow(&mut starts, i as f64 * 0.1));
        }
        assert!(!allow(&mut starts, 1.0));
        assert!(
            allow(&mut starts, RATE_SECONDS + 0.01),
            "the first start is old enough"
        );
    }

    #[test]
    fn sound_files_are_split_from_the_rest() {
        let s = |path: &str| Staged {
            resource: "r".into(),
            path: path.into(),
            hash: "0".repeat(64),
            file: path.into(),
        };
        let (sounds, rest) = split(vec![s("a.opus"), s("b.ztd"), s("c.s6mo"), s("d.OPUS")]);
        assert_eq!(
            sounds.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
            ["a.opus", "d.OPUS"]
        );
        assert_eq!(rest.len(), 2);
    }

    #[test]
    fn a_file_that_is_not_a_sound_is_refused() {
        let dir = std::env::temp_dir().join(format!("sixm-sounds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bad.opus");
        std::fs::write(&f, b"OggS but not really").unwrap();
        assert!(load(&f).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    fn clip(channels: u8, frames: usize) -> Arc<Clip> {
        use opus_pure::{Application, OpusEncoder};
        let mut e = OpusEncoder::new(48_000, usize::from(channels), Application::Audio).unwrap();
        let packets = (0..frames)
            .map(|f| {
                let pcm: Vec<f32> = (0..960 * usize::from(channels))
                    .map(|i| ((f * 960 + i / usize::from(channels)) as f32 * 0.06).sin() * 0.3)
                    .collect();
                let mut out = vec![0u8; 4000];
                let n = e.encode(&pcm, 960, &mut out).unwrap();
                out.truncate(n);
                out
            })
            .collect();
        Arc::new(Clip {
            channels,
            pre_skip: 312,
            samples: frames as u64 * 960 - 312,
            packets,
        })
    }

    #[cfg(windows)]
    #[test]
    fn a_sound_plays_its_samples_once_or_again_when_looped() {
        let c = clip(1, 10);
        let mut once = player::Voice::new(1, "r", c.clone(), Options::default(), [1.0; 2]).unwrap();
        let mut n = 0u64;
        let mut loud = 0.0f32;
        while let Some(s) = once.frame() {
            n += 1;
            loud = loud.max(s[0].abs());
            assert_eq!(s[0], s[1], "mono: both alike");
        }
        assert_eq!(n, c.samples);
        assert!(loud > 0.1, "it is heard: {loud}");
        let looped = Options {
            looped: true,
            ..Options::default()
        };
        let mut again = player::Voice::new(2, "r", c.clone(), looped, [1.0; 2]).unwrap();
        for _ in 0..c.samples * 3 {
            assert!(again.frame().is_some());
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_mixer_adds_the_sounds_and_lets_ended_ones_go() {
        let mut m = player::Mixer::default();
        let o = Options::default();
        m.voices
            .push(player::Voice::new(1, "r", clip(2, 3), o, [1.0; 2]).unwrap());
        m.voices
            .push(player::Voice::new(2, "r", clip(1, 60), o, [0.0; 2]).unwrap());
        let mut out = vec![[0.0f32; 2]; 48_000];
        m.mix(&mut out);
        assert_eq!(m.voices.len(), 1, "the short one ended");
        assert_eq!(m.voices[0].id, 2);
        assert!(
            out.iter().any(|s| s[0].abs() > 0.05),
            "the heard one is in the mix"
        );
        assert!(
            out[40_000..].iter().all(|s| s[0] == 0.0),
            "the silent one adds nothing"
        );
        assert!(out.iter().all(|s| s[0].abs() <= 1.0 && s[1].abs() <= 1.0));
    }
}
