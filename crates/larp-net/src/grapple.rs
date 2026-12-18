//! A second pose, drawn only by the player being held. An empty pose
//! releases the hold. A lost release expires with the last sample.
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const TAG: u8 = 0x84;
/// An actor can ask the server to recheck a live grip on this sample.
/// The held player always receives an ordinary TAG.
pub(crate) const RENEW_TAG: u8 = 0x85;
pub const FRESH: Duration = Duration::from_millis(250);
const HEADER: usize = 1 + 3 * 4 + 3 * 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub actor: u32,
    pub target: u32,
    /// The actor's pose sequence, also advanced on release.
    pub seq: u32,
    /// Actor relative to the held body, in metres and degrees.
    pub offset: [f32; 2],
    pub turn: f32,
    pub pose: Arc<[u8]>,
}

impl Frame {
    fn valid(&self) -> bool {
        self.actor != self.target
            && self.offset[0].hypot(self.offset[1]) <= 1.5
            && self.turn.abs() <= 180.0
            && self.pose.len() <= crate::MAX_POSE
    }

    pub(crate) fn encode(&self) -> Option<Vec<u8>> {
        if !self.valid() {
            return None;
        }
        let mut b = Vec::with_capacity(HEADER + self.pose.len());
        b.push(TAG);
        for value in [
            self.actor,
            self.target,
            self.seq,
            self.offset[0].to_bits(),
            self.offset[1].to_bits(),
            self.turn.to_bits(),
        ] {
            b.extend(value.to_le_bytes());
        }
        b.extend_from_slice(&self.pose);
        Some(b)
    }

    /// Strip the actor-only request before forwarding. A hit, push or release
    /// can finish an interaction but cannot start or prolong a hold.
    pub(crate) fn from_actor(
        mut bytes: bytes::Bytes,
        bits: u32,
    ) -> Option<(Self, bytes::Bytes, bool)> {
        let renew = bytes.first() == Some(&RENEW_TAG);
        if renew {
            let both = crate::world::GRAPPLE | crate::world::GRAPPLE_RENEW;
            if bits & both != both
                || bytes.len() > HEADER + crate::MAX_POSE
                || !bytes.get(HEADER..)?.starts_with(b"SXR2")
            {
                return None;
            }
            let mut plain = bytes::BytesMut::from(bytes);
            plain[0] = TAG;
            bytes = plain.freeze();
        }
        Some((Self::decode(&bytes)?, bytes, renew))
    }

    pub(crate) fn decode(b: &[u8]) -> Option<Self> {
        if b.first() != Some(&TAG) || !(HEADER..=HEADER + crate::MAX_POSE).contains(&b.len()) {
            return None;
        }
        let mut fields = b[1..HEADER].chunks_exact(4);
        let mut word = || Some(u32::from_le_bytes(fields.next()?.try_into().ok()?));
        let frame = Self {
            actor: word()?,
            target: word()?,
            seq: word()?,
            offset: [f32::from_bits(word()?), f32::from_bits(word()?)],
            turn: f32::from_bits(word()?),
            pose: b[HEADER..].into(),
        };
        frame.valid().then_some(frame)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Held(Arc<std::collections::VecDeque<(Frame, Instant)>>);

impl Held {
    // An expired sample also makes active() return None. Check the wire release itself.
    #[cfg(test)]
    pub(crate) fn released(&self, actor: u32, seq: u32) -> bool {
        self.0
            .back()
            .is_some_and(|(f, _)| f.actor == actor && f.seq == seq && f.pose.is_empty())
    }

    pub fn active(&self, now: Instant) -> Option<(&Frame, Instant)> {
        let (f, at) = self.0.back()?;
        (!f.pose.is_empty() && now.saturating_duration_since(*at) < FRESH).then_some((f, *at))
    }

    /// The actor is played a few frames behind. Use the same sample for
    /// the held player's arms, or the preceding one on a dropped datagram.
    pub fn at_pose(&self, now: Instant, seq: u32) -> Option<(&Frame, Instant)> {
        self.active(now)?;
        let (f, at) = self
            .0
            .iter()
            .rev()
            .find(|(f, _)| seq.wrapping_sub(f.seq) as i32 >= 0)?;
        (now.saturating_duration_since(*at) < FRESH).then_some((f, *at))
    }

    pub(crate) fn receive(&mut self, f: Frame, now: Instant) {
        if let Some((old, at)) = self.0.back() {
            if old.actor == f.actor {
                if f.seq.wrapping_sub(old.seq) as i32 <= 0
                    && now.saturating_duration_since(*at) < Duration::from_secs(1)
                {
                    return;
                }
            } else if f.pose.is_empty()
                || (!old.pose.is_empty() && now.saturating_duration_since(*at) < FRESH)
            {
                return;
            }
        }
        let clear = f.pose.is_empty() || self.active(now).is_none();
        let q = Arc::make_mut(&mut self.0);
        if clear {
            q.clear();
        }
        if q.len() == 8 {
            q.pop_front();
        }
        q.push_back((f, now));
    }

    pub(crate) fn forget(&mut self, id: u32) {
        if self
            .0
            .back()
            .is_some_and(|(f, _)| f.actor == id || f.target == id)
        {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(seq: u32) -> Frame {
        Frame {
            actor: 2,
            target: 3,
            seq,
            offset: [0.1, 0.6],
            turn: 180.,
            pose: vec![7; 120].into(),
        }
    }

    #[test]
    fn both_roles_draw_the_same_sample_even_when_newer_frames_are_ready() {
        let t = Instant::now();
        let mut rx = Held::default();
        for seq in [3, 5, 6] {
            rx.receive(frame(seq), t);
        }
        assert!(rx.at_pose(t, 2).is_none());
        assert_eq!(rx.at_pose(t, 4).unwrap().0.seq, 3);
        assert_eq!(rx.at_pose(t, 5).unwrap().0.seq, 5);
        rx.receive(
            Frame {
                pose: Arc::from([]),
                ..frame(7)
            },
            t,
        );
        assert!(rx.at_pose(t, 5).is_none());
        rx.receive(frame(8), t);
        assert!(rx.at_pose(t, 6).is_none());
    }

    #[test]
    fn only_a_negotiated_live_grip_can_request_renewal() {
        let bits = crate::world::GRAPPLE | crate::world::GRAPPLE_RENEW;
        let marked = |body: &[u8]| {
            let mut f = frame(3);
            f.pose = body.into();
            let mut bytes = f.encode().unwrap();
            bytes[0] = RENEW_TAG;
            bytes::Bytes::from(bytes)
        };
        let bytes = marked(b"SXR2grip");
        assert!(Frame::decode(&bytes).is_none());
        assert!(Frame::from_actor(bytes.clone(), crate::world::GRAPPLE).is_none());
        let (grip, normal, renew) = Frame::from_actor(bytes, bits).unwrap();
        assert!(renew);
        assert_eq!(Frame::decode(&normal), Some(grip));
        for body in [&b""[..], b"HIT1SXR2", b"OUT1\0\0SXR2"] {
            assert!(Frame::from_actor(marked(body), bits).is_none());
        }
    }

    #[test]
    fn only_a_bounded_frame_can_round_trip() {
        let f = frame(5);
        let mut bytes = f.encode().unwrap();
        assert_eq!(Frame::decode(&bytes), Some(f.clone()));
        for n in 0..HEADER {
            assert!(Frame::decode(&bytes[..n]).is_none());
        }
        bytes[13..17].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Frame::decode(&bytes).is_none());
        assert!(
            Frame {
                turn: f32::INFINITY,
                ..f.clone()
            }
            .encode()
            .is_none()
        );
        assert!(
            Frame {
                offset: [1.5, 1.5],
                ..f.clone()
            }
            .encode()
            .is_none()
        );
        assert!(
            Frame {
                pose: vec![0; crate::MAX_POSE + 1].into(),
                ..f
            }
            .encode()
            .is_none()
        );
    }

    #[test]
    fn a_release_rejects_late_frames_and_a_lost_release_expires() {
        let t = Instant::now();
        let mut rx = Held::default();
        rx.receive(frame(u32::MAX), t);
        assert!(rx.active(t).is_some());
        rx.receive(
            Frame {
                pose: Arc::from([]),
                ..frame(0)
            },
            t,
        );
        rx.receive(frame(u32::MAX), t);
        assert!(rx.active(t).is_none());
        rx.receive(frame(1), t);
        assert!(rx.active(t).is_some());
        assert!(rx.active(t + FRESH).is_none());
        rx.forget(2);
        assert!(rx.active(t).is_none());
    }
}
