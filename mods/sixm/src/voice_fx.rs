//! The sound of a voice heard over a radio or a phone channel
//! ([`larp_net::proto::VoiceEffect`]): put on each talker's decoded 16 kHz frames
//! before they are mixed, so it costs only the listener. A band-pass (two
//! high-pass and two low-pass biquads), a soft clip, and for the radio a little
//! static under the voice.
use larp_net::proto::VoiceEffect;

const RATE: f32 = 16_000.0;

/// How each effect sounds: the band it keeps (Hz), how hard it is clipped, the
/// static's level, and the gain after.
struct Shape {
    low: f32,
    high: f32,
    drive: f32,
    hiss: f32,
    gain: f32,
}

const RADIO: Shape = Shape {
    low: 400.0,
    high: 2_800.0,
    drive: 4.0,
    hiss: 0.02,
    gain: 1.3,
};
const PHONE: Shape = Shape {
    low: 300.0,
    high: 3_400.0,
    drive: 1.5,
    hiss: 0.0,
    gain: 1.15,
};

fn shape(effect: VoiceEffect) -> &'static Shape {
    match effect {
        VoiceEffect::Radio => &RADIO,
        VoiceEffect::Phone => &PHONE,
    }
}

/// A second-order filter (RBJ cookbook, Q = 1/sqrt 2), transposed direct form II.
#[derive(Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(high: bool, hz: f32) -> Self {
        let (sin, cos) = (std::f32::consts::TAU * hz / RATE).sin_cos();
        let alpha = sin / std::f32::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high {
            ((1.0 + cos) / 2.0, -(1.0 + cos))
        } else {
            ((1.0 - cos) / 2.0, 1.0 - cos)
        };
        Self {
            b: [b0 / a0, b1 / a0, b0 / a0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// One talker's effect and its filter history. A new effect, or none, starts clean.
#[derive(Default)]
pub(crate) struct VoiceFx(Option<(VoiceEffect, [Biquad; 4], u32)>);

impl VoiceFx {
    /// Puts `effect` on one frame; none leaves it as it is.
    pub(crate) fn frame(&mut self, effect: Option<VoiceEffect>, pcm: &mut [f32]) {
        let Some(effect) = effect else {
            self.0 = None;
            return;
        };
        let s = shape(effect);
        if self.0.as_ref().is_none_or(|(was, ..)| *was != effect) {
            let (hp, lp) = (Biquad::new(true, s.low), Biquad::new(false, s.high));
            self.0 = Some((effect, [hp, hp, lp, lp], 0x9E37_79B9));
        }
        let Some((_, filters, noise)) = &mut self.0 else {
            return;
        };
        for x in pcm.iter_mut() {
            // xorshift32: static without a dependency; added first, so it is band-limited too.
            *noise ^= *noise << 13;
            *noise ^= *noise >> 17;
            *noise ^= *noise << 5;
            let hiss = s.hiss * (*noise as f32 / u32::MAX as f32 * 2.0 - 1.0);
            let y = filters.iter_mut().fold(*x + hiss, |y, f| f.run(y));
            // Level with small signals, rounded off at the top.
            let y = (s.drive * y).tanh() / s.drive * s.gain;
            *x = if y.is_finite() {
                y.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Half a second of a sine at `hz`, in 20 ms frames, through `effect`: the
    /// last quarter second's level over the input's.
    fn kept(effect: Option<VoiceEffect>, hz: f32, amp: f32) -> f32 {
        let mut fx = VoiceFx::default();
        let mut out = Vec::new();
        for frame in 0..25 {
            let mut pcm: [f32; 320] = std::array::from_fn(|i| {
                amp * (std::f32::consts::TAU * hz * (frame * 320 + i) as f32 / RATE).sin()
            });
            fx.frame(effect, &mut pcm);
            out.extend(pcm);
        }
        rms(&out[out.len() / 2..]) / (amp / std::f32::consts::SQRT_2)
    }

    #[test]
    fn plain_voice_is_left_as_it_is() {
        let mut pcm = [0.25_f32; 320];
        VoiceFx::default().frame(None, &mut pcm);
        assert_eq!(pcm, [0.25; 320]);
        assert!((kept(None, 100.0, 0.3) - 1.0).abs() < 0.01);
    }

    #[test]
    fn radio_and_phone_keep_the_voice_band_and_cut_the_rest() {
        for effect in [VoiceEffect::Radio, VoiceEffect::Phone] {
            let speech = kept(Some(effect), 1_000.0, 0.3);
            assert!(speech > 0.6, "{effect:?} keeps 1 kHz: {speech}");
            for hz in [80.0, 6_500.0] {
                let cut = kept(Some(effect), hz, 0.3);
                assert!(cut < 0.15, "{effect:?} cuts {hz} Hz: {cut}");
            }
        }
        // The radio is narrower: 3.1 kHz is still in a phone's band, past a radio's.
        assert!(
            kept(Some(VoiceEffect::Radio), 3_100.0, 0.3)
                < kept(Some(VoiceEffect::Phone), 3_100.0, 0.3)
        );
    }

    #[test]
    fn the_radio_hisses_under_silence_and_the_phone_does_not() {
        let (mut radio, mut phone) = (VoiceFx::default(), VoiceFx::default());
        let (mut a, mut b) = ([0.0_f32; 320], [0.0_f32; 320]);
        for _ in 0..5 {
            (a, b) = ([0.0; 320], [0.0; 320]);
            radio.frame(Some(VoiceEffect::Radio), &mut a);
            phone.frame(Some(VoiceEffect::Phone), &mut b);
        }
        let hiss = rms(&a);
        assert!(hiss > 0.001 && hiss < 0.02, "light static: {hiss}");
        assert_eq!(rms(&b), 0.0);
    }

    #[test]
    fn a_loud_voice_stays_in_range() {
        for effect in [VoiceEffect::Radio, VoiceEffect::Phone] {
            let mut fx = VoiceFx::default();
            for _ in 0..10 {
                let mut pcm: [f32; 320] =
                    std::array::from_fn(|i| if i % 16 < 8 { 1.0 } else { -1.0 });
                fx.frame(Some(effect), &mut pcm);
                assert!(pcm.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
            }
        }
    }

    #[test]
    fn a_new_effect_starts_from_clean_filters() {
        let loud: [f32; 320] = std::array::from_fn(|i| if i % 16 < 8 { 1.0 } else { -1.0 });
        let (mut used, mut fresh) = (VoiceFx::default(), VoiceFx::default());
        used.frame(Some(VoiceEffect::Radio), &mut loud.clone());
        let (mut a, mut b) = ([0.1_f32; 320], [0.1_f32; 320]);
        used.frame(Some(VoiceEffect::Phone), &mut a);
        fresh.frame(Some(VoiceEffect::Phone), &mut b);
        assert_eq!(a, b);
    }
}
