//! Per-owner contact windows. No timers or extra delivery on the network.
use super::*;
const WINDOW: Duration = Duration::from_millis(400);
/// A blow's samples come together; it goes out soon, so that the one hit
/// reacts to this blow and not to the next.
const BLOW: Duration = Duration::from_millis(120);
/// The game keeps one melee action for a whole combo. Its blows are told
/// apart by the pause between them (540 ms and more, live 2026-12-14).
pub(super) const PAUSE: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(super) struct Contacts {
    action: Option<u64>,
    sent: bool,
    pub(super) seen: bool,
    interrupted: bool,
    wait_fall: bool,
    last: Option<Instant>,
    melee: Option<Sum>,
    car: Option<Sum>,
}

struct Sum {
    at: Instant,
    hit: Impact,
    strongest: i32,
}

fn add(slot: &mut Option<Sum>, now: Instant, mut hit: Impact, hp: i32) {
    hit.damage = hit.damage.min(hp);
    if let Some(s) = slot {
        let total = s.hit.damage.saturating_add(hit.damage).min(hp);
        let fall = if s.hit.ragdoll { Some(s.hit.impulse) } else { hit.ragdoll.then_some(hit.impulse) };
        if hit.damage > s.strongest {
            s.strongest = hit.damage;
            s.hit = hit;
        }
        s.hit.damage = total;
        if let Some(delta) = fall {
            s.hit.ragdoll = true;
            s.hit.impulse = delta;
        }
    } else {
        *slot = Some(Sum {
            at: now,
            strongest: hit.damage,
            hit,
        });
    }
}

fn drain(slot: &mut Option<Sum>, hits: &mut Vec<Impact>) -> bool {
    if let Some(s) = slot.take() {
        // A 189 recipient would still execute its damage event and
        // update last_hit for zero. Keep a shove only with real damage.
        if s.hit.damage > 0 {
            hits.push(s.hit);
            return true;
        }
    }
    false
}

impl Contacts {
    // Only after record() accepted the start of a new contact. A positive
    // puppet loss is attributed to our body in local_source/struck. Do not
    // promote proximity-only fallback, a fall hint or a replaced puppet.
    pub(super) fn own_blow(&self, action: Option<u64>, hit: Impact, peer: u32) -> bool {
        self.seen && action.is_some() && hit.kind == ImpactKind::Melee && hit.damage > 0
            && matches!(hit.target, EntityRef::Player(id) if id == peer)
    }

    pub(super) fn missing(&mut self) {
        self.interrupted |= self.last.is_some();
        self.wait_fall = false;
    }

    pub(super) fn finish_frame(&mut self, now: Instant, action: Option<u64>, hp: i32, hits: &mut Vec<Impact>) {
        if !std::mem::take(&mut self.seen) { self.missing(); }
        self.record(now, action, hp, None, false, hits);
    }

    #[cfg(test)]
    fn tick(&mut self, now: Instant, action: Option<u64>, hp: i32, sample: Option<Impact>, hits: &mut Vec<Impact>) {
        self.record(now, action, hp, sample, false, hits);
    }

    // Return true exactly when a new player melee reaction starts.
    pub(super) fn record(&mut self, now: Instant, action: Option<u64>, hp: i32,
        sample: Option<Impact>, eligible: bool, hits: &mut Vec<Impact>) -> bool {
        if hp <= 0 {
            *self = Self::default();
            return false;
        }
        let mut start = false;
        if self.action != action {
            drain(&mut self.melee, hits);
            self.action = action;
            self.sent = false;
            self.last = None;
            self.interrupted = false;
            self.wait_fall = false;
        }
        let age = |s: &Sum| now.saturating_duration_since(s.at);
        if self.car.as_ref().is_some_and(|s| age(s) >= WINDOW || s.hit.damage >= hp) {
            drain(&mut self.car, hits);
        }
        if self.melee.as_ref().is_some_and(|s| s.hit.damage == 0 && s.at != now) { self.melee = None; }
        let horizon = Duration::from_millis(250);
        if let Some(i) = sample.filter(|i| i.damage >= 0) {
            match i.kind {
                ImpactKind::Melee if action.is_some() && i.damage > 0 => {
                    let quiet = self.last.is_some_and(|at| now.saturating_duration_since(at) >= PAUSE);
                    if quiet && !self.interrupted {
                        drain(&mut self.melee, hits);
                        self.sent = false;
                    }
                    self.last = Some(now);
                    if !self.sent && !self.interrupted && self.melee.as_ref().is_none_or(|s| age(s) < BLOW) {
                        start = self.melee.as_ref().is_none_or(|s| s.hit.damage == 0);
                        if start { self.wait_fall = eligible; }
                        add(&mut self.melee, now, i, hp);
                    } else if i.ragdoll && self.wait_fall
                        && let Some(s) = self.melee.as_mut().filter(|s| age(s) <= horizon)
                    {
                        // A simultaneous late loss is outside the damage sum;
                        // still attach its confirmed fall to the pending blow.
                        s.hit.ragdoll = true;
                        s.hit.impulse = i.impulse;
                    }
                }
                ImpactKind::Melee if i.damage == 0 && i.ragdoll && action.is_some() && !self.sent && !self.interrupted => {
                    if self.wait_fall && self.melee.as_ref().is_some_and(|s| age(s) <= horizon) {
                        add(&mut self.melee, now, i, hp);
                    } else if self.last.is_none() && self.melee.is_none() {
                        // Only a same-tick leading proposal can accompany a first loss.
                        add(&mut self.melee, now, i, hp);
                    }
                }
                _ if i.damage == 0 => (),
                ImpactKind::Vehicle => add(&mut self.car, now, i, hp),
                _ => { start = i.kind == ImpactKind::Melee; hits.push(i); }
            }
        }
        if self.melee.as_ref().is_some_and(|s| (s.hit.damage > 0 && s.hit.ragdoll)
            || age(s) >= if self.wait_fall { horizon } else { BLOW }) {
            self.sent |= drain(&mut self.melee, hits);
        }
        let total = self
            .melee
            .as_ref()
            .map_or(0, |s| s.hit.damage)
            .saturating_add(self.car.as_ref().map_or(0, |s| s.hit.damage));
        if total >= hp {
            self.sent |= drain(&mut self.melee, hits);
            drain(&mut self.car, hits);
        }
        start
    }
}

// Called only after attribution to our ped or vehicle. A sampled shot
// takes priority over an overlapping action. Without either signal retain
// the old label and immediate delivery, never invent an action window.
pub(super) fn source(ours: bool, car: bool, active: bool, shot: bool, far: bool) -> Option<ImpactKind> {
    if !ours { return None; }
    if car { return Some(ImpactKind::Vehicle); }
    if shot { return Some(ImpactKind::Bullet); }
    if active { return Some(ImpactKind::Melee); }
    Some(if far { ImpactKind::Bullet } else { ImpactKind::Melee })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(kind: ImpactKind, damage: i32) -> Impact {
        Impact::hit(2, kind, damage, 0, [0.; 3])
    }
    // Exercise both continuous and separate local tasks. A received hit may start a
    // reaction but is not attributed damage on the other player's copy.
    fn emitted(frames: &[(Option<u64>, Option<Impact>)]) -> Vec<usize> {
        let mut c = Contacts::default();
        let mut out = Vec::new();
        let mut throws = Vec::new();
        let t = Instant::now();
        for (frame, (action, sample)) in frames.iter().copied().enumerate() {
            let now = t + Duration::from_millis(16 * frame as u64);
            c.seen = true;
            if let Some(i) = sample
                && c.record(now, action, 200, Some(i), false, &mut out)
                && c.own_blow(action, i, 2)
            {
                assert!(out.is_empty()); // no wait for the damage/fall sum
                throws.push(frame);
            }
            c.finish_frame(now, action, 200, &mut out);
        }
        throws
    }
    #[test]
    fn received_only_never_throws() {
        assert!(emitted(&[(Some(7), None), (Some(7), None)]).is_empty());
    }
    #[test]
    fn received_then_counter_throws_on_contact() {
        assert_eq!(emitted(&[(Some(7), None), (Some(7), Some(hit(ImpactKind::Melee, 13)))]), [1]);
    }
    #[test]
    fn own_punch_then_received_does_not_echo() {
        assert_eq!(emitted(&[(Some(7), Some(hit(ImpactKind::Melee, 13))), (Some(8), None)]), [0]);
    }
    #[test]
    fn consecutive_received_hits_never_throw() {
        assert!(emitted(&[(Some(7), None), (None, None), (Some(8), None), (Some(8), None)]).is_empty());
    }
    #[test]
    fn throw_requires_one_positive_matching_melee_start() {
        let i = hit(ImpactKind::Melee, 13);
        assert_eq!(emitted(&[(Some(7), Some(i)), (Some(7), Some(i))]), [0]);
        let mut c = Contacts::default();
        assert!(!c.own_blow(Some(1), i, 2));
        c.seen = true;
        assert!(!c.own_blow(None, i, 2));
        assert!(!c.own_blow(Some(1), i, 3));
        assert!(!c.own_blow(Some(1), hit(ImpactKind::Melee, 0), 2));
        assert!(!c.own_blow(Some(1), hit(ImpactKind::Bullet, 13), 2));
        assert!(!c.own_blow(Some(1), hit(ImpactKind::Vehicle, 13), 2));
    }

    #[test]
    fn contact_one_per_action_miss_distinct_actions_and_lethal() {
        let mut c = Contacts::default();
        let mut out = Vec::new();
        let t = Instant::now();
        c.tick(t, Some(1), 200, None, &mut out);
        c.tick(t, Some(2), 200, Some(hit(ImpactKind::Melee, 2)), &mut out);
        c.tick(t, Some(2), 200, Some(hit(ImpactKind::Melee, 4)), &mut out);
        assert!(out.is_empty());
        c.tick(t, Some(3), 12, Some(hit(ImpactKind::Melee, 12)), &mut out);
        c.tick(t, Some(3), 12, Some(hit(ImpactKind::Melee, 1)), &mut out);
        c.tick(t, None, 12, None, &mut out);
        assert_eq!(out, [hit(ImpactKind::Melee, 6), hit(ImpactKind::Melee, 12)]);
    }
    #[test]
    fn contact_deadline_is_not_a_new_blow_and_cars_are_separate() {
        let mut c = Contacts::default();
        let mut out = Vec::new();
        let t = Instant::now();
        for i in 0..52 {
            let at = t + Duration::from_millis(10 * i);
            for k in [ImpactKind::Melee, ImpactKind::Vehicle] {
                c.tick(at, Some(1), 200, Some(hit(k, 1)), &mut out);
            }
        }
        c.tick(t + Duration::from_secs(1), None, 200, None, &mut out);
        assert_eq!(
            out,
            [
                hit(ImpactKind::Melee, 12),
                hit(ImpactKind::Vehicle, 40),
                hit(ImpactKind::Vehicle, 12)
            ]
        );
    }
    #[test]
    fn every_blow_of_a_combo_counts_once() {
        let t = Instant::now();
        let mut c = Contacts::default();
        let mut out = Vec::new();
        for (ms, damage) in [(0, 13), (10, 1), (640, 13), (1400, 9), (1950, 30)] {
            c.tick(t + Duration::from_millis(ms), Some(1), 200, Some(hit(ImpactKind::Melee, damage)), &mut out);
            if ms != 0 { c.tick(t + Duration::from_millis(ms + 120), Some(1), 200, None, &mut out); }
        }
        assert_eq!(out.iter().map(|h| h.damage).collect::<Vec<_>>(), [14, 13, 9, 30]);
    }
    #[test]
    fn fall_is_part_of_one_positive_hit() {
        for delay in [125, 250, 251] {
            let t = Instant::now();
            let mut c = Contacts::default();
            let mut out = Vec::new();
            let loss = hit(ImpactKind::Melee, 9);
            c.record(t, Some(2), 80, Some(loss), true, &mut out);
            c.tick(t + BLOW, Some(2), 80, None, &mut out);
            assert!(out.is_empty());
            let mut fall = hit(ImpactKind::Melee, 0);
            fall.ragdoll = true;
            c.tick(t + Duration::from_millis(delay), Some(2), 80, Some(fall), &mut out);
            assert_eq!(out.len(), 1);
            assert_eq!((out[0].damage,out[0].ragdoll), (9,delay <= 250));
            c.tick(t + Duration::from_millis(320), Some(2), 80, Some(loss), &mut out);
            c.tick(t + Duration::from_millis(340), None, 80, None, &mut out);
            assert_eq!(&out[1..], &[loss]);
        }
    }

    #[test]
    fn late_loss_carries_fall_without_inflating_damage() {
        let t = Instant::now();
        let mut c = Contacts::default();
        let mut out = Vec::new();
        let mut i = hit(ImpactKind::Melee, 8);
        c.record(t, Some(1), 80, Some(i), true, &mut out);
        i.ragdoll = true;
        c.record(t+BLOW, Some(1), 80, Some(i), true, &mut out);
        assert_eq!(out,[i]);
    }

    #[test]
    fn confirmed_fatal_second_blow_does_not_wait() {
        let t = Instant::now();
        let mut c = Contacts::default();
        let mut out = Vec::new();
        let i = hit(ImpactKind::Melee, 8);
        c.record(t,Some(1),16,Some(i),true,&mut out);
        c.seen = true;
        c.finish_frame(t+BLOW,Some(1),16,&mut out);
        let now = t + Duration::from_millis(540);
        c.seen = true;
        c.record(now,Some(1),8,Some(i),false,&mut out);
        assert_eq!(out,[i,i]);
        c.finish_frame(now,Some(1),8,&mut out);
        assert_eq!(out.len(),2);
    }

    #[test]
    fn pause_is_since_the_last_positive_sample() {
        let t = Instant::now();
        let mut c = Contacts::default();
        let mut out = Vec::new();
        for (ms, first) in [(0,true),(199,false),(399,true)] {
            assert_eq!(c.record(t+Duration::from_millis(ms),Some(1),80,Some(hit(ImpactKind::Melee,8)),true,&mut out),first);
        }
        assert_eq!(out.len(),1);
        c.tick(t+Duration::from_millis(400),None,80,None,&mut out);
        assert_eq!(out.len(),2);
    }
    #[test]
    fn vehicle_attribution_precedes_swing_and_shot_and_flushes_lethal_once() {
        let now = Instant::now();
        let mut c = Contacts::default();
        let mut out = Vec::new();
        let car = source(true, true, true, true, false).unwrap();
        assert_eq!(car, ImpactKind::Vehicle);
        c.tick(now, Some(1), 8, Some(hit(car, 3)), &mut out);
        c.tick(now, None, 8, Some(hit(car, 5)), &mut out);
        assert_eq!(out, [hit(car, 8)]);
        c.tick(now + WINDOW, None, 8, None, &mut out);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn owner_window_survives_missing_and_replaced_replica() {
        let now = Instant::now();
        let mut c = Contacts::default();
        let mut out = Vec::new();
        c.tick(now, Some(9), 20, Some(hit(ImpactKind::Melee, 8)), &mut out);
        c.missing();
        c.tick(now + WINDOW, Some(9), 20, None, &mut out);
        c.tick(now + WINDOW, Some(9), 20, Some(hit(ImpactKind::Melee, 8)), &mut out);
        c.tick(now + WINDOW, None, 20, None, &mut out);
        assert_eq!(out, [hit(ImpactKind::Melee, 8)]);
    }

    #[test]
    fn zero_proposal_does_not_consume_later_lethal_same_action() {
        for car_lethal in [false, true] {
            let t = Instant::now();
            let mut c = Contacts::default();
            let mut out = Vec::new();
            let mut shove = hit(ImpactKind::Melee, 0);
            shove.ragdoll = true;
            c.tick(t, Some(7), 20, Some(shove), &mut out);
            if car_lethal {
                let car = hit(ImpactKind::Vehicle, 20);
                c.tick(t, Some(7), 20, Some(car), &mut out);
                assert_eq!(out, [car]);
                out.clear();
            }
            let later = t + Duration::from_millis(401);
            let lethal = hit(ImpactKind::Melee, 20);
            c.tick(later, Some(7), 20, Some(lethal), &mut out);
            c.tick(later, Some(7), 20, Some(lethal), &mut out);
            assert_eq!(out, [lethal]);
        }
    }

    #[test]
    fn zero_damage_shove_and_later_delta_share_one_contact() {
        for damage in [0, 8] {
            let now = Instant::now();
            let mut c = Contacts::default();
            let mut out = Vec::new();
            let mut shove = hit(ImpactKind::Melee, 0);
            shove.impulse = [1., 0., 0.];
            shove.ragdoll = true;
            c.tick(now, Some(1), 20, Some(shove), &mut out);
            c.tick(now, Some(1), 20, Some(hit(ImpactKind::Melee, damage)), &mut out);
            c.tick(now, None, 20, None, &mut out);
            shove.damage = damage;
            if damage > 0 { assert_eq!(out, [shove]); } else { assert!(out.is_empty()); }
        }
    }

    #[test]
    fn contact_attribution_equipped_blows_shots_and_environment() {
        // Item identity is metadata, never a reason to discard a melee loss.
        for held in [world::UNARMED, 1, 2, 3] { // fists, bat, knife, gun butt (symbolic fixtures)
            let mut c = Contacts::default();
            let mut out = Vec::new();
            let mut blow = hit(source(true,false,true,false,false).unwrap(), 8);
            blow.weapon = held;
            assert_eq!(blow.kind, ImpactKind::Melee);
            let now = Instant::now();
            c.tick(now, Some(1), 50, Some(blow), &mut out);
            c.tick(now, None, 50, None, &mut out);
            assert_eq!(out, [blow]);
        }
        assert_eq!(source(true,false,true,true,false), Some(ImpactKind::Bullet));
        assert_eq!(source(true,false,false,false,true), Some(ImpactKind::Bullet));
        assert_eq!(source(false,false,true,false,false), None); // fire without local attribution
        let mut c = Contacts::default();
        let mut out = Vec::new();
        let uncertain = hit(source(true,false,false,false,false).unwrap(),3);
        c.tick(Instant::now(),None,20,Some(uncertain),&mut out);
        assert_eq!(out,[uncertain]); // 189 fallback without a shot hint
    }
}


#[derive(Default, Debug)]
pub(super) struct Reactions {
    pub(super) loss: crate::combat::fall::Observation,
    pub(super) shove: Shove,
    blow: Option<Blow>,
    pub(super) placement: crate::pose::grapple::Placement,
    pub(super) facing: crate::pose::grapple::Facing,
    grab: Option<(Guid, Guid, Instant)>,
    breakaway: Option<(Guid, Guid, Instant)>,
    interrupted: Option<(Guid, Guid, Instant)>,
    flinch: Option<(Guid, Guid, Instant)>,
    flinch_extra: Duration,
    // None until the first owner sample, 1 once the handback is complete.
    flinch_mix: Option<f32>,
}

#[derive(Debug)]
struct Blow {
    hit: Instant,
    contact: Instant,
    sent: Option<Instant>,
}

impl Reactions {
    // The local stumble can start before the damage sample. Tie the wait
    // to this contact only, even when the next punch is already queued.
    pub(super) fn track(&mut self, hit: Instant, contacts: &Contacts, now: Instant) {
        let pending = contacts.melee.as_ref().filter(|s| s.hit.damage > 0).map(|s| s.at);
        if let Some(blow) = self.blow.as_mut().filter(|b| b.hit == hit) {
            if pending != Some(blow.contact) {
                blow.sent.get_or_insert(now);
            }
        } else if let Some(contact) = pending
            && contact.saturating_duration_since(hit) <= BLOW
            && hit.saturating_duration_since(contact) <= BLOW
        {
            self.blow = Some(Blow { hit, contact, sent: None });
        }
    }

    pub(super) fn age(&self, hit: Instant, now: Instant) -> Duration {
        let Some(blow) = self.blow.as_ref().filter(|b| b.hit == hit) else {
            return self.shove.age(hit, now);
        };
        // The other game cannot respond until we send the damage. Bound
        // the wait even if we stop seeing the player before the send.
        let latest = hit + (WINDOW - REACT_LOCAL);
        now.saturating_duration_since(blow.sent.unwrap_or(latest).min(latest))
    }
}

// A release can be a short gap in one grab (up to 119 ms in the trace)
// or the start of the push away. Give that movement time to play on the
// same two bodies. Only another confirmed grip can restart this window.
const BREAKAWAY: Duration = Duration::from_millis(950);
const RETURN: Duration = Duration::from_millis(320);

// Keep steering off until *after* the owner's idle pose has blended in.
// Both clients use the same point in the push, even on a lost sample.
pub(crate) fn owner_weight(age: Duration) -> f32 {
    let t = (age.saturating_sub(BREAKAWAY).as_secs_f32() / RETURN.as_secs_f32()).min(1.);
    t * t * (3. - 2. * t)
}

// The damage message can trail the first sample by 250 ms. Leave time
// to see the rest of the movement after the receiver confirms that loss.
pub(super) const FLINCH: Duration = crate::combat::fall::STANDING;
pub(super) const FLINCH_RETURN: Duration = Duration::from_millis(180);

pub(super) fn flinch_weight(age: Duration) -> Option<f32> {
    if age >= FLINCH + FLINCH_RETURN { return None; }
    let t = age.saturating_sub(FLINCH).as_secs_f32() / FLINCH_RETURN.as_secs_f32();
    Some(t * t * (3. - 2. * t))
}

// Ordinary poses may still show our own hit when they come back through
// the playback buffer. Blend at the age of the displayed sample. Bound
// this extra hold to one buffer so a stalled stream cannot pin the pose.
pub(super) fn return_weight(age: Duration, lag: Duration) -> Option<f32> {
    flinch_weight(age.saturating_sub(lag.min(larp_net::grapple::FRESH)))
}

#[test]
fn delayed_owner_poses_cannot_replay_the_same_flinch_on_handback() {
    let ms = Duration::from_millis;
    assert_eq!(return_weight(ms(700), ms(200)), Some(0.));
    assert_eq!(return_weight(ms(930), ms(200)), Some(0.5));
    assert_eq!(return_weight(ms(1020), ms(200)), None);
    assert_eq!(return_weight(ms(1070), ms(400)), None);
}

#[test]
fn a_delayed_flinch_keeps_its_task_until_the_owner_has_blended_in() {
    let ms = Duration::from_millis;
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let t = Instant::now();
    r.contact(me, ped, t);
    assert_eq!(r.blend_flinch(ms(800), ms(200)), Some(0.));
    assert!(r.holding_flinch(ms(820)));
    assert_eq!(r.blend_flinch(ms(930), ms(200)), Some(0.5));
    assert!(r.holding_flinch(ms(930)));
    assert_eq!(r.blend_flinch(ms(940), ms(250)), Some(0.5));
    assert_eq!(r.blend_flinch(ms(1020), ms(200)), None);
    assert!(!r.holding_flinch(ms(1020)));
    assert_eq!(r.blend_flinch(ms(1030), ms(250)), None);

    r.contact(me, ped, t + ms(1200));
    assert_eq!(r.blend_flinch(ms(600), ms(200)), Some(0.));
    assert!(r.holding_flinch(ms(900)));
    assert!(!r.holding_flinch(ms(1070)));
    assert_eq!(r.blend_flinch(ms(1100), ms(500)), None);
}

#[test]
fn live_reaction_samples_extend_the_same_flinch_and_its_handback_only() {
    let ms = Duration::from_millis;
    let t = Instant::now();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let mut r = Reactions::default();
    r.contact(me, ped, t);
    for (age, live) in [(600, Some(true)), (650, None), (680, Some(true)), (760, Some(true))] {
        r.follow_flinch(me, ped, t + ms(age), || live);
        assert!(r.sending_flinch(ms(age)));
        assert_eq!(r.blend_flinch(ms(age), Duration::ZERO), Some(0.));
    }
    r.follow_flinch(me, ped, t + ms(800), || None);
    assert!(r.sending_flinch(ms(859)));
    assert!(!r.sending_flinch(ms(860)));
    r.follow_flinch(me, ped, t + ms(870), || panic!("late sample restarted a hit"));
    assert_eq!(r.blend_flinch(ms(1050), ms(100)), Some(0.5));
    assert_eq!(r.blend_flinch(ms(1140), ms(100)), None);
    assert!(!r.holding_flinch(ms(1140)));

    r.contact(me, ped, t);
    r.follow_flinch(ped, me, t + ms(625), || panic!("wrong pair"));
    r.follow_flinch(me, ped, t + ms(625), || None);
    assert!(!r.sending_flinch(ms(640)));
    r.contact(me, ped, t);
    r.follow_flinch(me, ped, t + ms(625), || Some(true));
    r.follow_flinch(me, ped, t + ms(650), || Some(false));
    assert!(!r.sending_flinch(ms(650)));

    r.contact(me, ped, t);
    for age in (600..1200).step_by(50) {
        r.follow_flinch(me, ped, t + ms(age), || Some(true));
    }
    assert!(r.sending_flinch(ms(1199)));
    assert!(!r.sending_flinch(ms(1200)));
}

#[test]
fn a_late_first_sample_cannot_restart_a_finished_local_flinch() {
    let ms = Duration::from_millis;
    let mut r = Reactions::default();
    assert!(r.holding_flinch(ms(819)));
    assert!(!r.holding_flinch(ms(820)));
    assert_eq!(r.blend_flinch(ms(850), ms(200)), None);
    assert!(!r.holding_flinch(ms(850)));
}

#[test]
fn grab_needs_both_roles_and_ends_on_release_or_body_change() {
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let other = Guid { low: 2, high: 2 };
    let now = Instant::now();
    for (holding, held, who) in [(false,true,me),(true,false,me),(true,true,other)] {
        r.observe_grab(me, ped, holding, held, who, now);
        assert!(!r.grabbed(me, ped, now));
    }
    r.observe_grab(me, ped, true, true, me, now);
    assert!(r.grabbed(me, ped, now));
    assert!(!r.grabbed(me, other, now));
    assert!(!r.grabbed(other, ped, now));
    assert!(!r.grabbed(me, ped, now + Duration::from_secs(1)));
    r.observe_grab(me, ped, false, false, Guid::NONE, now);
    assert!(!r.grabbed(me, ped, now));
}

impl Reactions {
    pub(super) fn end_contact(&mut self) {
        self.end_grab();
        self.flinch = None;
        self.flinch_extra = Duration::ZERO;
        self.flinch_mix = None;
    }

    pub(super) fn end_grab(&mut self) {
        self.grab = None;
        self.breakaway = None;
        self.interrupted = None;
    }

    pub(super) fn interrupt(&mut self, me: Guid, ped: Guid, now: Instant) {
        if self.playing_grab(me, ped, now) {
            self.end_grab();
            self.interrupted = Some((me, ped, now));
        }
    }

    pub(super) fn contact(&mut self, me: Guid, ped: Guid, now: Instant) {
        if self.grab.is_none() {
            // A knee can land in a short gap in the grip flags. Keep the
            // pair until the same gap closes or becomes a real separation.
            if self.breakaway_age(me, ped, now).is_none_or(|age| age >= crate::pose::grapple::GRIP_GAP) {
                self.breakaway = None;
            }
            self.flinch = Some((me, ped, now));
            self.flinch_extra = Duration::ZERO;
            self.flinch_mix = None;
        }
    }

    pub(super) fn flinch_age(&self, me: Guid, ped: Guid, now: Instant) -> Option<Duration> {
        let (a, b, at) = self.flinch?;
        (a == me && b == ped && self.grab.is_none() && self.breakaway.is_none())
            .then(|| now.saturating_duration_since(at))
    }

    pub(super) fn sending_flinch(&self, age: Duration) -> bool {
        age < FLINCH + self.flinch_extra
    }

    // Only the same body still playing a reaction can extend the original
    // contact. A missing read gets a short gap. Once the stream ends or
    // handback starts, another task must not revive it.
    pub(super) fn follow_flinch(&mut self, me: Guid, ped: Guid, now: Instant,
        sample: impl FnOnce() -> Option<bool>) {
        use crate::combat::fall::{REACTION_GAP, STANDING_MAX};
        let Some(age) = self.flinch_age(me, ped, now) else { return };
        if age < FLINCH - REACTION_GAP || !self.sending_flinch(age)
            || self.flinch_mix.is_some_and(|mix| mix > 0.) { return; }
        match sample() {
            Some(true) => self.flinch_extra = (age + REACTION_GAP).min(STANDING_MAX) - FLINCH,
            Some(false) => self.flinch_extra = age.saturating_sub(FLINCH),
            None => {}
        }
    }

    pub(super) fn holding_flinch(&self, age: Duration) -> bool {
        // The task decision precedes pose selection each tick. Protect the
        // last displayed blend until it finishes or the buffer runs dry.
        let age = age.saturating_sub(self.flinch_extra);
        match self.flinch_mix {
            None => flinch_weight(age).is_some(),
            Some(mix) => mix < 1. && return_weight(age, larp_net::grapple::FRESH).is_some(),
        }
    }

    pub(super) fn blend_flinch(&mut self, age: Duration, lag: Duration) -> Option<f32> {
        if !self.holding_flinch(age) { return None; }
        // A later packet with an older cursor must never replay the hit.
        let next = return_weight(age.saturating_sub(self.flinch_extra), lag).unwrap_or(1.);
        let mix = self.flinch_mix.unwrap_or(0.).max(next);
        self.flinch_mix = Some(mix);
        (mix < 1.).then_some(mix)
    }

    fn observe_grab(&mut self, me: Guid, ped: Guid, holding: bool, held: bool, who: Guid, now: Instant) {
        // A confirmed counter returns this pair to ordinary playback.
        // A lingering native flag must not start the same grip again.
        if let Some((a, b, last)) = self.interrupted.take()
            && (a, b) == (me, ped) && now.saturating_duration_since(last) < PAUSE
        {
            let last = if holding && held && who == me { now } else { last };
            self.interrupted = Some((me, ped, last));
            return;
        }
        let previous = self.grab.take();
        if !me.is_some() || !ped.is_some() || me == ped || (who.is_some() && who != me) {
            self.breakaway = None;
            self.flinch = None;
        } else if holding && held && who == me {
            self.grab = Some((me, ped, now));
            self.breakaway = None;
            self.flinch = None;
        } else if let Some((a, b, at)) = previous {
            self.breakaway = ((a, b) == (me, ped) && now.saturating_duration_since(at) < PAUSE)
                .then_some((me, ped, now));
        } else if self.breakaway_age(me, ped, now).is_none_or(|age| age >= BREAKAWAY + RETURN
            || (self.flinch.is_some() && age >= crate::pose::grapple::GRIP_GAP)) {
            self.breakaway = None;
        }
    }

    pub(super) fn grabbed(&self, me: Guid, ped: Guid, now: Instant) -> bool {
        self.grab.is_some_and(|(a,b,at)| (me,ped) == (a,b) && now.saturating_duration_since(at) < PAUSE)
    }

    pub(super) fn breakaway_age(&self, me: Guid, ped: Guid, now: Instant) -> Option<Duration> {
        let (a, b, at) = self.breakaway?;
        ((a, b) == (me, ped)).then(|| now.saturating_duration_since(at))
    }

    pub(super) fn playing_grab(&self, me: Guid, ped: Guid, now: Instant) -> bool {
        self.grab_weight(me, ped, now).is_some()
    }

    pub(super) fn grab_weight(&self, me: Guid, ped: Guid, now: Instant) -> Option<f32> {
        if self.grabbed(me, ped, now) { return Some(0.); }
        let age = self.breakaway_age(me, ped, now)?;
        (age < BREAKAWAY + RETURN).then(|| owner_weight(age))
    }

    pub(super) fn check_grab(&mut self, m: &Mod, local: Option<Guid>, ped: Guid, can_finish: bool) -> bool {
        use larp_mod_api::{Args, natives as n};
        let me = local.unwrap_or(Guid::NONE);
        let holding = me.is_some() && m.call(n::GET_PED_IS_GRAPPLING, &Args::new().guid(me)).is_some_and(|r| r.bool());
        let held = holding && m.call(n::GET_PED_IS_BEING_GRAPPLED, &Args::new().guid(ped)).is_some_and(|r| r.bool());
        let who = if held { m.call(n::_GET_PED_GRAPPLER, &Args::new().guid(ped)).map(|r| r.guid()) } else { None };
        let now = Instant::now();
        let before = self.playing_grab(me, ped, now);
        let was_held = self.grab.is_some();
        self.observe_grab(me, ped, holding, held, who.unwrap_or(Guid::NONE), now);
        if self.breakaway.is_some() && (!can_finish || !world::can_take_task(m, ped)) {
            self.breakaway = None;
        }
        if !before && self.grab.is_some() {
            m.log("fight: local grab confirmed");
        }
        if was_held && self.breakaway.is_some() {
            crate::pvplog::line("grab_exit", "continuing paired movement");
        }
        self.playing_grab(me, ped, now)
    }
}

#[test]
fn brief_gaps_do_not_split_a_grab_or_cut_off_the_push_away() {
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let t = Instant::now();
    let ms = |n| t + Duration::from_millis(n);
    // Consecutive changes of the native hold flags during one grab.
    for (held, at) in [(true,0), (false,384), (true,434), (false,589), (true,637),
                       (false,735), (true,854), (false,2968)] {
        if !held { r.observe_grab(me, ped, true, true, me, ms(at - 16)); }
        r.observe_grab(me, ped, held, held, if held { me } else { Guid::NONE }, ms(at));
        assert_eq!(r.grabbed(me, ped, ms(at)), held);
        assert!(r.playing_grab(me, ped, ms(at)), "pair dropped at {at} ms");
    }
    for age in [45, 119, 220, 370, 500, 700, 850] {
        r.observe_grab(me, ped, false, false, Guid::NONE, ms(2968 + age));
        assert!(r.playing_grab(me, ped, ms(2968 + age)));
    }
    let done = ms(2968) + BREAKAWAY + RETURN;
    r.observe_grab(me, ped, false, false, Guid::NONE, done);
    assert!(!r.playing_grab(me, ped, done));
}

#[test]
fn a_breakaway_cannot_start_on_its_own_or_transfer_to_another_body() {
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let other = Guid { low: 2, high: 2 };
    let t = Instant::now();
    for (actor, target, who) in [(Guid::NONE,ped,Guid::NONE), (me,other,Guid::NONE),
                                 (other,ped,Guid::NONE), (me,ped,other)] {
        let mut r = Reactions::default();
        r.observe_grab(me, ped, false, false, Guid::NONE, t);
        assert!(!r.playing_grab(me, ped, t));
        r.observe_grab(me, ped, true, true, me, t);
        r.observe_grab(me, ped, false, false, Guid::NONE, t);
        assert!(r.playing_grab(me, ped, t));
        r.observe_grab(actor, target, who.is_some(), who.is_some(), who, t);
        assert!(!r.playing_grab(me, ped, t));
        assert!(!r.playing_grab(actor, target, t));
    }
}

#[test]
fn the_owner_blends_back_after_the_push_and_a_new_hit_takes_priority() {
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let t = Instant::now();
    r.observe_grab(me, ped, true, true, me, t);
    r.observe_grab(me, ped, false, false, Guid::NONE, t);
    assert_eq!(r.grab_weight(me, ped, t + PAUSE), Some(0.));
    // Steering and the periodic task clear must wait for the blend too.
    assert!(r.playing_grab(me, ped, t + BREAKAWAY + RETURN / 2));
    assert!(r.grab_weight(me, ped, t + BREAKAWAY + RETURN / 4).unwrap() < 0.2);
    assert_eq!(r.grab_weight(me, ped, t + BREAKAWAY + RETURN / 2), Some(0.5));
    assert_eq!(r.grab_weight(me, ped, t + BREAKAWAY + RETURN), None);
    assert!(!r.playing_grab(me, ped, t + BREAKAWAY + RETURN));
    r.contact(me, ped, t + PAUSE);
    assert_eq!(r.grab_weight(me, ped, t + PAUSE), None);
    assert_eq!(r.flinch_age(me, ped, t + PAUSE), Some(Duration::ZERO));
    r.observe_grab(me, ped, true, true, me, t);
    r.observe_grab(me, ped, false, false, Guid::NONE, t + PAUSE);
    assert!(!r.playing_grab(me, ped, t + PAUSE));
    r.observe_grab(me, ped, true, true, me, t);
    r.end_grab();
    r.observe_grab(me, ped, false, false, Guid::NONE, t);
    assert!(!r.playing_grab(me, ped, t));
}

#[test]
fn a_knee_during_a_brief_grip_gap_stays_in_the_pair() {
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    r.observe_grab(me, ped, true, true, me, t);
    r.observe_grab(me, ped, false, false, Guid::NONE, at(16));
    r.contact(me, ped, at(60));
    assert!(r.playing_grab(me, ped, at(80)));
    assert_eq!(r.flinch_age(me, ped, at(80)), None);
    r.observe_grab(me, ped, true, true, me, at(135));
    assert!(r.grabbed(me, ped, at(135)));
    assert_eq!(r.flinch_age(me, ped, at(135)), None);
    r.observe_grab(me, ped, false, false, Guid::NONE, at(160));
    r.contact(me, ped, at(205));
    r.observe_grab(me, ped, false, false, Guid::NONE, at(301));
    assert!(!r.playing_grab(me, ped, at(301)));
    assert_eq!(r.flinch_age(me, ped, at(301)), Some(Duration::from_millis(96)));
}

#[test]
fn a_counter_stops_the_grip_until_the_native_pair_has_released() {
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let t = Instant::now();
    r.observe_grab(me, ped, true, true, me, t);
    r.interrupt(me, ped, t);
    for i in 1..=12 {
        let at = t + Duration::from_millis(i * 50);
        r.observe_grab(me, ped, i != 4, true, me, at);
        assert!(!r.playing_grab(me, ped, at));
    }
    let later = t + Duration::from_secs(1);
    r.observe_grab(me, ped, true, true, me, later);
    assert!(r.grabbed(me, ped, later));
}

#[test]
fn a_delayed_damage_event_still_leaves_a_visible_standing_reaction() {
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let t = Instant::now();
    r.contact(me, ped, t);
    let received = t + Duration::from_millis(250);
    let age = r.flinch_age(me, ped, received + Duration::from_millis(300)).unwrap();
    assert!(age < FLINCH);
}

#[test]
fn a_flinch_cannot_survive_a_grab_or_a_body_change() {
    let mut r = Reactions::default();
    let me = Guid { low: 1, high: 1 };
    let ped = Guid { low: 2, high: 1 };
    let other = Guid { low: 2, high: 2 };
    let t = Instant::now();
    r.contact(me, ped, t);
    assert_eq!(r.flinch_age(me, ped, t + PAUSE), Some(PAUSE));
    assert_eq!(r.flinch_age(me, other, t), None);
    assert_eq!(r.flinch_age(other, ped, t), None);
    r.observe_grab(me, ped, true, true, me, t);
    r.contact(me, ped, t);
    r.observe_grab(me, ped, false, false, Guid::NONE, t);
    assert_eq!(r.flinch_age(me, ped, t), None);
}

// Never promote the zero-loss melee fall proposal in Contacts. Only this
// separately attributed, fresh native shove can enter the Push lane.
#[derive(Debug,Default)]
pub(super) struct Shove {
    prior: Option<(Guid, Guid, Instant, bool, bool, Vector3, bool)>,
    pending: Option<(Instant, Impact)>,
    last: Option<Instant>,
    visual: Option<Instant>,
    token: Option<u32>,
    released: Option<Instant>,
}

impl Shove {
    // Steering resumes before the 80 ms pose blend finishes. Losing
    // eligibility for another shove must not erase that blend.
    pub(super) fn stop(&mut self, now: Instant) {
        let visual = self.visual.filter(|&hit| now >= self.end(hit));
        *self = Self { visual, released: self.released, ..Default::default() };
    }

    pub(super) fn observe(&mut self, m:&Mod, now:Instant, me:Guid, ped:Guid, id:u32,
        action:Option<u64>, aim:Option<(Guid,Guid)>) -> bool {
        use larp_mod_api::{Args, natives as n};
        let old = self.prior.take();
        let read = || {
            // The native's integer argument is not documented. Validate the
            // chosen sample window live; never infer a shove from a fall.
            let shoved = m.call(n::_HAS_PED_BEEN_SHOVED_RECENTLY,&Args::new().guid(ped).int(150))?.bool();
            let ours = m.call(n::HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY,
                &Args::new().guid(ped).guid(me).bool(true).bool(true))?.bool();
            Some((shoved,ours,world::velocity_read(m,ped)?,world::is_ragdoll(m,ped)))
        };
        let Some((shoved,ours,v,down)) = read() else { self.pending=None; return false };
        self.prior = Some((me,ped,now,shoved,ours,v,down));
        let Some((_,_,_,was,marked,before,was_down)) = old.filter(|&(a,b,t,..)|
            a == me && b == ped && now.saturating_duration_since(t)<=Duration::from_millis(150))
            else { self.pending=None; return false };
        if let Some((at,i)) = self.pending
            && Self::consume_source(now.saturating_duration_since(at), ours, i.target==EntityRef::Player(id))
        {
            // The positive-loss path owns damage until the contact closes.
            // Consume only our own marker, never manufacture a low sample:
            // a failed clear leaves the next edge disarmed.
            world::clear_damage(m,ped);
        }
        if let Some((_,ref mut i)) = self.pending && down && !was_down
            && shoved && ours && aim == Some((me,ped)) && action.is_some() {
            i.ragdoll = true;
            if let Some(d) = crate::combat::fall::push([v.x-before.x,v.y-before.y,v.z-before.z]) { i.impulse=d; }
        }
        if !Self::proof(!was && shoved,!marked && ours,action,aim==Some((me,ped)))
            || was_down || !crate::combat::attacking(me)
            || game::in_any_vehicle(m,me)!=Some(false) || !crate::story::free(m) { return false; }
        let Some(at) = game::coords(m,ped) else { return false };
        let Some(delta) = crate::combat::fall::push([v.x-before.x,v.y-before.y,v.z-before.z]) else { return false };
        let mut i=Impact::hit(id,ImpactKind::Push,0,world::UNARMED,[at.x,at.y,at.z]);
        static CONTACT: std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(1);
        i.shove_id=Some(CONTACT.fetch_add(1,std::sync::atomic::Ordering::Relaxed));
        i.impulse=delta;
        i.ragdoll=down;
        self.queue(now,i)
    }

    fn consume_source(age:Duration, ours:bool, same:bool)->bool {
        ours && same && (BLOW..=WINDOW).contains(&age)
    }
    fn proof(fresh:bool, attributed:bool, action:Option<u64>, targeted:bool)->bool {
        fresh && attributed && action.is_some() && targeted
    }
    fn queue(&mut self, now:Instant, i:Impact)->bool {
        if !i.valid_shove() || self.last.is_some_and(|t| now.saturating_duration_since(t)<WINDOW) { return false; }
        self.last=Some(now);
        self.pending=Some((now,i));
        self.visual=None;
        self.token=i.shove_id;
        self.released=None;
        true
    }
    // Use the exact observation timestamp for both the native marker
    // cleanup and the close, even on a slow frame.
    pub(super) fn finish(&mut self, peer:u32, sample:Option<Impact>, hits:&mut Vec<Impact>) -> bool {
        let Some((_,_,now,..)) = self.prior else { return false };
        self.drain(now,peer,sample,hits);
        self.pending.is_some_and(|(start,_)| start==now)
    }
    fn drain(&mut self, now:Instant, peer:u32, sample:Option<Impact>, hits:&mut Vec<Impact>) {
        if sample.is_some_and(|i| i.damage>0) { self.pending=None; return; }
        if let Some((at,i)) = self.pending && now.saturating_duration_since(at)>=BLOW {
            self.pending=None;
            if now.saturating_duration_since(at)<=WINDOW && i.target==EntityRef::Player(peer) {
                hits.push(i);
            }
        }
    }
    pub(super) fn bind(&mut self, hit:Option<Instant>) {
        // Either native may rise first, but an unrelated later hit cannot renew ownership.
        if self.visual.is_none() && let (Some(at), Some(hit))=(self.last,hit)
            && hit.saturating_duration_since(at)<=BLOW && at.saturating_duration_since(hit)<=BLOW {
            self.visual=Some(hit);
        }
    }
    pub(super) fn receipt(&mut self, token:u32, first:u32, shown:u32, now:Instant) {
        if self.token==Some(token) && self.pending.is_none()
            && shown.wrapping_sub(first)<(1<<31)
            && let Some(hit)=self.visual && now<hit+WINDOW {
            self.released.get_or_insert(now.max(hit+REACT_LOCAL));
        }
    }
    fn end(&self,hit:Instant)->Instant { self.released.unwrap_or(hit+WINDOW) }
    pub(super) fn holding(&self,hit:Instant,now:Instant)->bool {
        self.visual==Some(hit) && now<self.end(hit)
    }
    pub(super) fn age(&self,hit:Instant,now:Instant)->Duration {
        if self.visual==Some(hit) { REACT_LOCAL+now.saturating_duration_since(self.end(hit)) }
        else { now.saturating_duration_since(hit) }
    }
}

#[test]
fn only_a_proven_shove_drains_once_without_damage() {
    let now=Instant::now();
    let mut s=Shove::default();
    assert!(!Shove::proof(false,true,Some(1),true));
    assert!(!Shove::proof(true,false,Some(1),true));
    assert!(!Shove::proof(true,true,None,true));
    assert!(!Shove::proof(true,true,Some(1),false));
    assert!(Shove::proof(true,true,Some(1),true));
    let i=Impact::hit(5,ImpactKind::Push,0,0,[0.;3]);
    let mut hits=vec![];
    assert!(s.queue(now,i));
    assert!(!s.queue(now,i));
    s.bind(Some(now));
    s.drain(now,5,None,&mut hits);
    assert!(hits.is_empty());
    s.drain(now+BLOW,5,None,&mut hits);
    s.drain(now+WINDOW,5,None,&mut hits);
    assert_eq!(hits,vec![i]);
    assert!(s.holding(now,now+BLOW));
    assert!(s.holding(now,now+REACT_LOCAL));
    assert!(!s.holding(now,now+WINDOW));
    assert_eq!(s.age(now,now+WINDOW),REACT_LOCAL);
    assert_eq!(s.age(now+BLOW,now+WINDOW),WINDOW-BLOW);
    assert!(!Shove::consume_source(Duration::ZERO,true,true));
    assert!(!Shove::consume_source(BLOW,false,true));
    assert!(!Shove::consume_source(BLOW,true,false));
    assert!(Shove::consume_source(BLOW,true,true));
    assert!(!Shove::proof(true,false,Some(2),true)); // still marked
    assert!(Shove::proof(true,true,Some(2),true)); // observed low then high
    assert!(s.queue(now+WINDOW,i));
    s.drain(now+WINDOW,5,Some(Impact::hit(5,ImpactKind::Melee,1,0,[0.;3])),&mut hits);
    s.drain(now+WINDOW+BLOW,5,None,&mut hits);
    assert_eq!(hits.len(),1);
}

#[test]
fn handback_needs_the_correct_receipt_and_response_pose() {
    let t=Instant::now();
    let mut s=Shove::default();
    let mut i=Impact::hit(2,ImpactKind::Push,0,0,[0.;3]);
    i.shove_id=Some(42);
    s.queue(t,i);
    let hit=t+Duration::from_millis(17);
    s.bind(None);
    s.bind(Some(hit));
    s.drain(t+BLOW,2,None,&mut vec![]);
    let now=t+Duration::from_millis(240);
    s.receipt(41,7,7,now);
    s.receipt(42,7,6,now);
    assert!(s.holding(hit,now));
    s.receipt(42,7,7,now);
    assert!(!s.holding(hit,now));
    assert_eq!(s.age(hit,now),REACT_LOCAL);
    s.stop(now);
    assert_eq!(blend_hit(s.age(hit, now + Duration::from_millis(40))), 0.5);
    assert_eq!(blend_hit(s.age(hit, now + Duration::from_millis(80))), 1.);
}

#[test]
fn a_pending_blow_cannot_blend_back_to_the_pose_before_contact() {
    let start = Instant::now();
    let ms = Duration::from_millis;
    for (eligible, sent) in [(false, 120), (true, 250), (true, 50)] {
        let mut contacts = Contacts::default();
        let mut reaction = Reactions::default();
        let mut out = vec![];
        let hit = Impact::hit(2, ImpactKind::Melee, 8, 0, [0.; 3]);
        assert!(contacts.record(start, Some(1), 100, Some(hit), eligible, &mut out));
        reaction.track(start, &contacts, start);
        assert!(out.is_empty());
        assert_eq!(blend_hit(reaction.age(start, start + ms(sent))), 0.);
        // A released attack closes the contact early.
        let action = (sent != 50).then_some(1);
        contacts.finish_frame(start + ms(sent), action, 100, &mut out);
        reaction.track(start, &contacts, start + ms(sent));
        assert_eq!(out, [hit]);
        let end = start + (ms(sent) + REACT_LOCAL).min(WINDOW);
        reaction.track(start, &contacts, end);
        assert_eq!(blend_hit(reaction.age(start, end)), 0.);
        assert_eq!(blend_hit(reaction.age(start, end + ms(40))), 0.5);
        assert_eq!(blend_hit(reaction.age(start, end + ms(80))), 1.);
        assert_eq!(reaction.age(end, end + ms(20)), ms(20));
    }
}
