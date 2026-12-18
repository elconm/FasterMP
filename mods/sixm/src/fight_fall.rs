//! Legacy Impact is a proposal only. Confirm local body, swing, life and damage.
use super::*;
use larp_net::ImpactKind;
use std::collections::BTreeMap;

#[path = "fight_recoil.rs"]
mod recoil;
use recoil::Recoil;

pub(crate) fn push(delta: [f32;3]) -> Option<[f32;3]> {
    if !delta.iter().all(|v| v.is_finite()) { return None; }
    let [x,y,z] = delta;
    // Ignore vertical launches and falls. Preserve only bounded planar motion.
    if z.abs() > 3.0 { return None; }
    let length = x.hypot(y);
    if !length.is_finite() { return None; }
    let scale = 2.0 / length.max(2.0);
    Some([x*scale,y*scale,0.0])
}

const CUE: Duration = Duration::from_millis(1500);
// A grab can lead into the first damaging hit of a combo (2.7 s in the
// fight trace). A standing reaction still needs fresh playback and HP loss.
const WINDUP: Duration = Duration::from_secs(3);
// Consecutive punches and kicks in one action arrived 1539 and 1673 ms
// apart. Keep the stricter cue for a shove or knockdown.
fn cue_window(standing: bool, first: bool) -> Duration {
    if !standing { CUE } else if first { WINDUP } else { Duration::from_secs(2) }
}
const WAIT: Duration = Duration::from_millis(150);
const BLAME: Duration = Duration::from_millis(250);
pub(crate) const RECOIL_LIMIT: f32 = 7.;
pub(crate) const STANDING: Duration = Duration::from_millis(640);
pub(crate) const REACTION_GAP: Duration = Duration::from_millis(100);
pub(crate) const STANDING_MAX: Duration = Duration::from_millis(1200);

#[derive(Default,Debug)]
pub(crate) struct Observation {
    previous: Option<(Guid, Guid, u64, Instant, Vector3, bool)>,
    confirmed: Option<Instant>,
}

impl Observation {
    // Life changes discard the entire Observation in puppets. A new,
    // incompatible loss invalidates attribution even within the same move.
    pub(crate) fn sample(&mut self, m: &Mod, ped: Guid, action: Option<u64>,
        aim: Option<(Guid, Guid)>, eligible: bool, blame: Option<Option<bool>>) -> Option<[f32;3]>
    {
        let old = std::mem::take(self);
        let id = action.filter(|_| eligible)?;
        let (me, target) = aim?;
        if target != ped || world::is_falling(m,ped) || world::is_in_air(m,ped) { return None; }
        let velocity = world::velocity_read(m,ped)?;
        let down = world::is_ragdoll(m,ped);
        self.observe(old, me, ped, id, Instant::now(), velocity, down, blame)
    }

    fn observe(&mut self, old: Self, me: Guid, ped: Guid, id: u64, now: Instant,
        velocity: Vector3, down: bool, blame: Option<Option<bool>>) -> Option<[f32;3]>
    {
        self.previous = Some((me, ped, id, now, velocity, down));
        let prior = old.previous.filter(|&(actor,body,serial,time,_,_)|
            (actor,body,serial) == (me,ped,id) && now.saturating_duration_since(time) <= WAIT);
        self.confirmed = match blame {
            Some(Some(false)) => Some(now),
            Some(_) => None,
            None => prior.as_ref().and(old.confirmed)
                .filter(|&at| now.saturating_duration_since(at) <= BLAME),
        };
        let (_,_,_,_,v,was_down) = prior?;
        if !down { return None; }
        self.confirmed.take()?;
        if was_down { return None; }
        push([velocity.x-v.x,velocity.y-v.y,velocity.z-v.z])
    }
}

#[derive(Clone,Copy)]
pub(super) struct Check {
    ped: Guid,
    actor: Guid,
    from: u32,
    cue: Instant,
    /// When the swing or the last blow of its combo came: what must be recent.
    alive: Instant,
    received: Instant,
    contact: Vector3,
    /// Only a fall or shove carries motion. A standing hit uses the two local bodies.
    delta: Option<[f32;3]>,
    hp: i32,
}

#[derive(Default)]
struct Gate {
    visual: Option<Check>,
    visual_cut: Option<Instant>,
    visual_frame: Option<(Instant, bool)>,
    new_hit: bool,
    recoil: Option<Recoil>,
    last_recoil: Option<Instant>,
    receipt: Option<(Guid,u32,u32,Instant)>,
    pending: Option<(Check, Recheck)>,
    later_frame: bool,
    body: Option<Guid>,
    since: Option<Instant>,
    last: Option<Instant>,
    senders: BTreeMap<u32,Instant>,
    /// A swing aimed at us: its player's copy, when it came, and when it or
    /// the last blow of its combo did.
    swings: BTreeMap<u32,(Guid,Instant,Instant)>,
}

impl Gate {
    fn counter(&self, me: Guid, id: u32, actor: Guid, now: Instant) -> bool {
        self.new_hit && self.visual.is_some_and(|c| self.shows_hit(me, id, actor, c.received, now))
    }

    fn visual_end(&self, loss: Instant) -> Instant {
        let end = loss + STANDING;
        // Two consecutive samples can keep the reaction live across the
        // fallback boundary. A lone late packet cannot restart the fade.
        match self.visual_frame {
            Some((last, true)) => (last + REACTION_GAP).clamp(end, loss + STANDING_MAX),
            _ => end,
        }
    }

    fn shows_hit(&self, me: Guid, id: u32, actor: Guid, frame: Instant, now: Instant) -> bool {
        self.visual.is_some_and(|c| {
            self.body == Some(me) && (c.ped, c.from, c.actor) == (me, id, actor)
                && frame < self.visual_end(c.received)
                && now.saturating_duration_since(frame) < larp_net::grapple::FRESH
                && frame >= c.cue
                && self.visual_cut.is_none_or(|cut| frame < cut)
                && c.received.saturating_duration_since(frame) <= Duration::from_millis(300)
        })
    }

    fn visual_weight(&mut self, me: Guid, id: u32, actor: Guid, frame: Instant, now: Instant) -> f32 {
        let Some(c) = self.visual else { return 0. };
        if !self.shows_hit(me, id, actor, frame, now) { return 0.; }
        // Playback checks the latest sample first, then the earlier ones
        // it can still display. Neither those nor repeat renders renew it.
        if self.visual_frame.is_none_or(|(last, _)| frame > last) {
            let continuous = self.visual_frame.is_some_and(|(last, _)| frame.duration_since(last) < REACTION_GAP);
            self.visual_frame = Some((frame, continuous));
        }
        let fade = Duration::from_millis(120);
        // Longer reactions need a continuous stream of verified samples.
        // This only affects playback, never damage or recoil.
        let last = self.visual_end(c.received);
        let end = self.visual_cut.map_or(last, |cut| last.min(cut)) + fade;
        let t = (end.saturating_duration_since(now).as_secs_f32() / fade.as_secs_f32()).min(1.);
        t * t * (3. - 2. * t)
    }

    // A flinch can't use up a later fall in this combo. Limit it separately
    // across all attackers, including two blows delivered in the same frame.
    fn start_recoil(&mut self, c: &Check, recoil: Recoil, now: Instant) -> Result<(), Reason> {
        c.fresh(now)?;
        if self.body != Some(c.ped) { return Err("binding"); }
        if self.swings.get(&c.from) != Some(&(c.actor, c.cue, c.received)) { return Err("cue-changed"); }
        self.limit(c.from, now)?;
        if self.last_recoil.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(400)) {
            return Err("recoil-limit");
        }
        self.last_recoil = Some(now);
        self.recoil = Some(recoil);
        Ok(())
    }

    /// The cue for a blow from `from` by `source`: the swing's copy, when the
    /// swing came, and when it or its last blow did. One swing is told for a
    /// whole combo, so a blow that hurts and knocks nobody over keeps the cue
    /// for the next within [`cue_window`]. A fall takes it. Before,
    /// the first blow took it, and a fall on a later blow of a combo was
    /// always refused.
    fn cue(&mut self, from:u32, source:Option<Guid>, hurt:bool, fall:bool, now:Instant) -> Option<(Guid,Instant,Instant)> {
        let (actor,cue,last) = self.swings.remove(&from)?;
        let window = cue_window(hurt && !fall, cue == last);
        if now.saturating_duration_since(last) > window { return None; }
        if hurt && !fall && source == Some(actor) { self.swings.insert(from,(actor,cue,now)); }
        Some((actor,cue,last))
    }
    // Validate the same cue we saw before calling into the game. A shove
    // consumes it once; zero damage never extends a combo.
    fn take_shove(&mut self, c: &Check, now: Instant) -> bool {
        if self.body != Some(c.ped) || self.swings.get(&c.from) != Some(&(c.actor,c.cue,c.alive))
            || c.fresh(now).is_err() || !self.reserve(c.from,now) { return false; }
        self.swings.remove(&c.from);
        true
    }
    fn ready(&self, from:u32, now:Instant) -> bool {
        self.limit(from, now).is_ok()
    }
    fn reserve(&mut self, from:u32, now:Instant) -> bool {
        if !self.ready(from,now) { return false; }
        self.recoil = None;
        self.visual = None;
        self.last = Some(now);
        self.senders.retain(|_,t| now.saturating_duration_since(*t) < Duration::from_secs(3));
        self.senders.insert(from,now);
        true
    }
}

fn gate() -> std::sync::MutexGuard<'static,Gate> {
    static GATE: std::sync::LazyLock<Mutex<Gate>> = std::sync::LazyLock::new(Default::default);
    GATE.lock().unwrap_or_else(|e|e.into_inner())
}

impl Gate {
    fn new_damage(&mut self) {
        // A later dispatch could account for the next observed HP loss.
        if matches!(self.pending, Some((_, Recheck::Loss))) {
            self.pending = None;
            self.later_frame = false;
        }
    }

    fn take_later(&mut self) -> Option<(Check, Recheck)> {
        // The puppets have now had a tick to respond to this contact.
        // The remaining visual must not cancel a subsequent grab.
        self.new_hit = false;
        if !self.later_frame { return None; }
        self.later_frame = false;
        self.pending.take()
    }

    fn rearm(&mut self, body: Option<Guid>, now: Instant) {
        self.body = body;
        self.since = body.map(|_| now);
        self.receipt = None;
        self.visual = None;
        self.visual_cut = None;
        self.visual_frame = None;
        self.new_hit = false;
        self.recoil = None;
        self.last_recoil = None;
        self.swings.clear();
        self.pending = None;
        self.later_frame = false;
        self.senders.retain(|_,t| now.saturating_duration_since(*t) < Duration::from_secs(3));
    }

    fn limit(&self, from: u32, now: Instant) -> Result<(), &'static str> {
        let age = |t| now.saturating_duration_since(t);
        if self.since.is_none_or(|t| age(t) < Duration::from_secs(2)) { return Err("grace"); }
        if self.last.is_some_and(|t| age(t) < Duration::from_secs(1)) { return Err("global-limit"); }
        if self.senders.get(&from).is_some_and(|&t| age(t) < Duration::from_secs(3)) { return Err("sender-limit"); }
        Ok(())
    }
}

pub(crate) fn connected() { *gate() = Gate::default(); }

pub(crate) fn reset(body: Option<Guid>) { gate().rearm(body, Instant::now()); }

pub(crate) fn visual_weight(me: Guid, id: u32, actor: Guid, frame: Instant, now: Instant) -> f32 {
    gate().visual_weight(me, id, actor, frame, now)
}

// Only a verified loss from the other member of the pair can interrupt
// the local grip. A swing or an animation packet alone is not contact.
pub(crate) fn counter(me: Guid, id: u32, actor: Guid, now: Instant) -> bool {
    gate().counter(me, id, actor, now)
}

pub(crate) fn swing(from:u32, actor:Option<Guid>) {
    let now = Instant::now();
    let mut g=gate();
    g.swings.retain(|_,(_,_,t)| now.saturating_duration_since(*t) <= WINDUP);
    g.swings.remove(&from);
    // A new windup invalidates further samples of the old hit. Give the
    // already verified pose a short fade instead of dropping it in one tick.
    if g.visual.is_some_and(|c| c.from == from) { g.visual_cut.get_or_insert(now); }
    let cancelled = g.pending.is_some_and(|(c, _)| c.from == from);
    if cancelled { g.pending = None; g.later_frame = false; }
    if let Some(ped)=actor { g.swings.insert(from,(ped,now,now)); }
    drop(g);
    if cancelled { crate::stats::event("ev=fall refused reason=cue-invalidated".to_owned()); }
}

type Reason = &'static str;

fn local(m: &Mod, player: Guid) -> Result<(), Reason> {
    if !falls() { return Err("option"); }
    if crate::scene::alone() { return Err("scene"); }
    if !world::screen_faded_in(m) { return Err("fade"); }
    if !m.call(n::IS_GAMEPLAY_CAM_RENDERING,&Args::new()).is_some_and(|r|r.bool()) { return Err("camera"); }
    if game::player_ped(m) != Some(player) { return Err("body"); }
    if game::in_any_vehicle(m,player) != Some(false) { return Err("vehicle"); }
    if world::is_in_air(m,player) { return Err("air"); }
    Ok(())
}

impl Check {
    fn fresh(&self, now: Instant) -> Result<(), Reason> {
        let window = cue_window(self.delta.is_none(), self.cue == self.alive);
        if now.saturating_duration_since(self.alive) > window { return Err("cue-age"); }
        if now.saturating_duration_since(self.received) > WAIT { return Err("deadline"); }
        Ok(())
    }

    fn validate(&self, m: &Mod) -> Result<(i32, Vector3, Vector3), Reason> {
        self.fresh(Instant::now())?;
        local(m, self.ped)?;
        if game::in_any_vehicle(m,self.actor) != Some(false) { return Err("actor-vehicle"); }
        if !world::health(m,self.actor).is_some_and(|h|h>0) { return Err("actor-life"); }
        let a = game::coords(m,self.actor).ok_or("actor-position")?;
        let b = game::coords(m,self.ped).ok_or("position")?;
        if !(a.distance(b) <= 4.0) { return Err("range"); }
        if !(b.distance(self.contact) <= 4.0) { return Err("contact"); }
        let hp = game::health(m,self.ped).ok_or("health")?;
        if life_sample(m,self.ped,Some(hp)) != Some(false) { return Err("life"); }
        let g = gate();
        if g.body != Some(self.ped) { return Err("binding"); }
        g.limit(self.from,Instant::now())?;
        Ok((hp, a, b))
    }
}

// A zero loss never goes through APPLY_DAMAGE_TO_PED. Take only the
// horizontal magnitude; the two local bodies determine its direction.
fn knockback(actor: Vector3, player: Vector3, i: &Impact) -> Option<[f32; 2]> {
    if !i.valid_shove() { return None; }
    away(actor, player, i.impulse[0].hypot(i.impulse[1]).clamp(0.85, 2.))
}

// The attacking game measured a change of velocity on its copy. A turn
// or stop there can point back at the attacker in the receiving game.
fn away(actor: Vector3, player: Vector3, speed: f32) -> Option<[f32; 2]> {
    let x = player.x - actor.x;
    let y = player.y - actor.y;
    let len = x.hypot(y);
    if !(0.05..=4.).contains(&len) || !speed.is_finite() || speed <= 0. { return None; }
    let speed = speed.min(2.);
    Some([x/len*speed, y/len*speed])
}

fn shove_allowed(free: bool, grid: bool, moving: bool, ready: bool, alive: bool, on_foot: bool, scene: bool) -> bool {
    free && !grid && !moving && ready && alive && on_foot && !scene
}

#[test]
fn shove_requires_live_free_roam_on_foot_outside_scenes_and_grid() {
    for bits in 0..128 {
        let set = |n: u32| bits & (1_i32 << n) != 0;
        assert_eq!(shove_allowed(set(0),set(1),set(2),set(3),set(4),set(5),set(6)),bits==57);
    }
}

pub(super) fn shove(m:&Mod, ped:Guid, actor:Guid, from:u32, hit:&Impact) {
    let now = Instant::now();
    let Some((who,cue,alive)) = gate().swings.get(&from).copied() else { return };
    if who != actor || actor == ped || !shove_allowed(crate::story::free(m),crate::resources::race_grid_busy(),
        crate::tp::busy(),world::can_take_task(m,ped),life_sample(m,ped,game::health(m,ped)) == Some(false),
        game::in_any_vehicle(m,ped) == Some(false),crate::scene::alone()) { return; }
    let check = Check {ped,actor,from,cue,alive,received:now,contact:Vector3::new(hit.at[0],hit.at[1],hit.at[2]),
        delta:Some(hit.impulse),hp:0};
    let Ok((_, a, b)) = check.validate(m) else { return };
    let Some(v) = world::velocity_read(m,ped) else { return };
    let Some([x,y]) = knockback(a,b,hit) else { return };
    if !v.z.is_finite() || !(v.x.hypot(v.y) <= 7.) { return; }
    if !gate().take_shove(&check, Instant::now()) { return; }
    if hit.ragdoll && !world::trigger_nm_ragdoll(m,ped,crate::takeoff::RAGDOLL_INITIAL_MIN_MS,crate::takeoff::RAGDOLL_INITIAL_MAX_MS) { return; }
    if world::set_velocity(m,ped,Vector3::new(v.x+x,v.y+y,v.z))
        && let Some(contact)=hit.shove_id {
        gate().receipt=Some((ped,from,contact,Instant::now()));
    }
}

// This is a post-dispatch pose, not proof of which animation the game chose.
pub(crate) fn pose_sent(client:&Client, me:Guid, seq:u32, sampled:Instant) {
    let mut g=gate();
    let Some((body,to,contact,applied))=g.receipt else {return};
    let age=sampled.saturating_duration_since(applied);
    if age<Duration::from_millis(16) {return}
    g.receipt=None;
    if body==me && g.body==Some(me) && age<=WAIT {
        drop(g);
        client.shove_pose(to,contact,seq);
    }
}

#[test]
fn shove_is_planar_points_away_and_refuses_damage() {
    let a = Vector3::new(2.,0.,0.);
    let b = Vector3::new(0.,0.,0.);
    let mut i = Impact::hit(3,ImpactKind::Push,0,0,[0.;3]);
    i.impulse = [1.,0.,0.];
    assert_eq!(knockback(a,b,&i),Some([-1.,0.]));
    assert_eq!(knockback(b,b,&i),None);
    i.damage = 1;
    assert!(i.player_push());
    assert_eq!(knockback(a,b,&i),None);
}

fn proposal(g: &mut Gate, ped: Guid, from: u32, source: Option<Guid>, hit: &Impact, now: Instant) -> Result<Check, Reason> {
    if hit.kind != ImpactKind::Melee { return Err("kind"); }
    let fall = hit.ragdoll && hit.damage > 0;
    let (actor,cue,alive) = g.cue(from, source, hit.damage > 0, fall, now).ok_or("no-cue")?;
    if hit.damage <= 0 { return Err("proposal"); }
    if source != Some(actor) || actor == ped { return Err("source"); }
    if !hit.at.iter().all(|x| x.is_finite()) { return Err("coordinates"); }
    if hit.impulse[2] != 0.0 || !(hit.impulse[0].hypot(hit.impulse[1]) <= 2.001) { return Err("motion"); }
    let delta = if fall {
        Some(push(hit.impulse).ok_or("motion")?)
    } else {
        if hit.impulse != [0.;3] { return Err("motion"); }
        None
    };
    Ok(Check { actor, cue, alive, from, ped, received: now,
        contact: Vector3::new(hit.at[0],hit.at[1],hit.at[2]),
        delta, hp: 0 })
}

#[test]
fn recoil_is_limited_separately_and_cleared_on_fall_or_respawn() {
    let mut g = Gate::default();
    let t = Instant::now();
    let me = Guid { low: 1, high: 1 };
    let actor = Guid { low: 2, high: 1 };
    let hit = Impact::hit(1, ImpactKind::Melee, 5, world::UNARMED, [0.;3]);
    g.rearm(Some(me), t);
    let now = t + Duration::from_secs(3);
    g.swings.insert(2, (actor, now, now));
    let attempt = |g: &mut Gate, at| {
        let c = proposal(g, me, 2, Some(actor), &hit, at).unwrap();
        let r = Recoil::new(me, Vector3::default(), Vector3::new(1.,0.,0.), at).unwrap();
        g.start_recoil(&c, r, at)
    };
    assert_eq!(attempt(&mut g, now), Ok(()));
    assert_eq!(attempt(&mut g, now + Duration::from_millis(399)), Err("recoil-limit"));
    let next = now + Duration::from_millis(400);
    assert_eq!(attempt(&mut g, next), Ok(()));
    assert!(g.reserve(2, next));
    assert!(g.recoil.is_none());
    let later = next + Duration::from_secs(4);
    g.swings.insert(2, (actor, later, later));
    assert_eq!(attempt(&mut g, later), Ok(()));
    g.rearm(Some(actor), later);
    assert!(g.recoil.is_none());
    assert!(g.swings.is_empty());
}

#[test]
fn a_standing_hit_cannot_supply_a_direction_or_skip_attribution() {
    let t = Instant::now();
    let me = Guid { low: 1, high: 1 };
    let actor = Guid { low: 2, high: 1 };
    let hit = Impact::hit(1, ImpactKind::Melee, 5, world::UNARMED, [0.;3]);
    let accepts = |source, hit| {
        let mut g = Gate::default();
        g.swings.insert(2, (actor, t, t));
        proposal(&mut g, me, 2, source, &hit, t).is_ok()
    };
    assert!(!accepts(None, hit));
    assert!(!accepts(Some(me), hit));
    assert!(!accepts(Some(actor), Impact { damage: 0, ..hit }));
    assert!(!accepts(Some(actor), Impact { kind: ImpactKind::Vehicle, ..hit }));
    assert!(!accepts(Some(actor), Impact { impulse: [1.,0.,0.], ..hit }));
    assert!(!accepts(Some(actor), Impact { at: [f32::NAN,0.,0.], ..hit }));
}

#[test]
fn a_standing_combo_can_span_the_observed_gaps() {
    let t = Instant::now();
    let mut g = Gate::default();
    let actor = Guid { low: 2, high: 1 };
    g.swings.insert(2, (actor,t,t));
    for ms in [650, 1292, 2831, 4504] {
        assert!(g.cue(2, Some(actor), true, false, t + Duration::from_millis(ms)).is_some());
    }
    // The longer flinch window must not authorize a delayed knockdown.
    assert!(g.cue(2, Some(actor), true, true, t + Duration::from_millis(6150)).is_none());
}

#[test]
fn a_long_opening_still_needs_a_recent_blow_to_authorize_a_fall() {
    let t = Instant::now();
    let actor = Guid { low: 2, high: 1 };
    let me = Guid { low: 1, high: 1 };
    let hit = Impact::hit(1, ImpactKind::Melee, 30, world::UNARMED, [0.;3]);
    let mut g = Gate::default();
    let first = t + Duration::from_millis(2708);
    g.swings.insert(2, (actor,t,t));
    assert!(g.cue(2, Some(actor), true, true, first).is_none());
    g.swings.insert(2, (actor,t,t));
    let contact = proposal(&mut g, me, 2, Some(actor), &hit, first).unwrap();
    assert!(contact.fresh(first).is_ok());
    assert!(g.cue(2, Some(actor), true, false, first + Duration::from_millis(1339)).is_some());
    g.swings.insert(2, (actor,t,t));
    assert!(proposal(&mut g, me, 2, Some(actor), &hit, t + WINDUP + WAIT).is_err());
}

#[test]
fn ordinary_blows_can_move_us_and_keep_the_cue_for_a_later_fall() {
    let mut g = Gate::default();
    let t = Instant::now();
    let me = Guid { low: 1, high: 1 };
    let actor = Guid { low: 2, high: 1 };
    let mut hit = Impact::hit(1, ImpactKind::Melee, 5, world::UNARMED, [0.;3]);
    assert!(proposal(&mut g, me, 2, Some(actor), &hit, t).is_err());
    g.swings.insert(2, (actor, t, t));
    let first = proposal(&mut g, me, 2, Some(actor), &hit, t + Duration::from_secs(1)).unwrap();
    assert_eq!(first.delta, None);
    hit.ragdoll = true;
    let last = proposal(&mut g, me, 2, Some(actor), &hit, t + Duration::from_secs(2)).unwrap();
    assert_eq!(last.delta, Some([0.;3]));
    assert!(!g.swings.contains_key(&2));
}

pub(super) fn before(m:&Mod, ped:Guid, from:u32, source:Option<Guid>, hit:&Impact) -> Result<Check, Reason> {
    let mut check = {
        let mut g = gate();
        g.new_damage();
        proposal(&mut g, ped, from, source, hit, Instant::now())?
    };
    if check.delta.is_none() && (!crate::story::free(m) || crate::resources::race_grid_busy() || crate::tp::busy()) {
        return Err("busy");
    }
    check.hp = check.validate(m)?.0;
    if world::is_ragdoll(m,ped) || !world::can_take_task(m,ped) { return Err("initial-busy"); }
    Ok(check)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recheck { Loss, Pose }

fn confirm_loss(before: i32, hp: i32, standing: bool, retry: Option<Recheck>) -> Result<bool, Reason> {
    match retry {
        Some(Recheck::Pose) if hp != before => Err("health-changed"),
        Some(Recheck::Pose) => Ok(true),
        None if standing && hp == before => Ok(false),
        _ if hp >= before => Err("no-live-loss"),
        _ => Ok(true),
    }
}

#[test]
fn wait_one_frame_for_damage_then_require_the_same_loss_until_playback() {
    assert_eq!(confirm_loss(100, 100, true, None), Ok(false));
    assert_eq!(confirm_loss(100, 100, false, None), Err("no-live-loss"));
    assert_eq!(confirm_loss(100, 100, true, Some(Recheck::Loss)), Err("no-live-loss"));
    assert_eq!(confirm_loss(100, 90, true, Some(Recheck::Loss)), Ok(true));
    assert_eq!(confirm_loss(90, 90, true, Some(Recheck::Pose)), Ok(true));
    assert_eq!(confirm_loss(90, 80, true, Some(Recheck::Pose)), Err("health-changed"));
}

fn defer(c: Check, check: Recheck) -> Result<Reason, Reason> {
    let mut g = gate();
    if g.pending.is_some_and(|(p, _)| p.delta.is_some() || c.delta.is_none()) {
        return Err("pending-full");
    }
    g.later_frame = false;
    g.pending = Some((c, check));
    Ok(match check {
        Recheck::Loss => "ev=recoil pending reason=health",
        Recheck::Pose if c.delta.is_some() => "ev=fall pending reason=replay",
        Recheck::Pose => "ev=recoil pending reason=replay",
    })
}

fn decide(m: &Mod, c: Check, later: Option<(Recheck, &View)>) -> Result<Reason, Reason> {
    let retry = later.map(|(check, _)| check);
    let ped = c.ped;
    let (hp, actor, player) = c.validate(m)?;
    if !confirm_loss(c.hp, hp, c.delta.is_none(), retry)? {
        return defer(c, Recheck::Loss);
    }
    let down = world::is_ragdoll(m,ped);
    if (down && c.delta.is_none()) || (!down && !world::can_take_task(m,ped)) { return Err("busy"); }
    // The target may have the reaction frames before the damage event.
    // Only a confirmed health loss can make them visible. Displaying them
    // neither repeats damage nor authorizes another physics impulse.
    if c.delta.is_none() {
        let mut g = gate();
        if g.swings.get(&c.from) != Some(&(c.actor, c.cue, c.received)) { return Err("cue-changed"); }
        if retry != Some(Recheck::Pose) {
            g.visual = Some(c);
            g.visual_cut = None;
            g.visual_frame = None;
            g.new_hit = true;
        }
    }
    if !world::in_melee_action(m,c.actor) {
        let stamp = crate::pose::assignment(c.from,c.actor,Some(c.cue));
        if stamp != Some(true) && !later.is_some_and(|(check, view)| {
            check == Recheck::Pose && c.delta.is_none()
                && crate::pose::grapple::played_hit(view, c.ped, c.from, c.received)
        }) {
            // A regular pose can be several game frames behind the damage.
            // Keep the original deadline and require unchanged post-hit HP.
            if retry.is_some() && c.delta.is_some() {
                return Err(if stamp.is_none() { "pose-busy" } else { "no-replay" });
            }
            return defer(Check { hp, ..c }, Recheck::Pose);
        }
    }
    let Some(delta) = c.delta else {
        let now = Instant::now();
        let recoil = Recoil::new(ped, actor, player, now).ok_or("direction")?;
        gate().start_recoil(&c, recoil, now)?;
        return Ok("ev=recoil queued");
    };
    let v = world::velocity_read(m,ped).ok_or("velocity")?;
    {
        let mut g = gate();
        let now = Instant::now();
        c.fresh(now)?;
        if g.body != Some(ped) { return Err("binding"); }
        if !g.reserve(c.from,now) { return Err("limit-changed"); }
    }
    if !down && !world::trigger_nm_ragdoll(m,ped,crate::takeoff::RAGDOLL_INITIAL_MIN_MS,crate::takeoff::RAGDOLL_INITIAL_MAX_MS) {
        return Err("title");
    }
    if let Some([x, y]) = away(actor, player, delta[0].hypot(delta[1]))
        && v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
    {
        let _ = world::set_velocity(m,ped,Vector3::new(v.x+x,v.y+y,v.z));
    }
    Ok(if down {"ev=fall taken reason=already-down"} else {"ev=fall taken reason=validated"})
}

fn report_result(m:&Mod, fall:bool, result:Result<Reason,Reason>) {
    let event = if fall { "fall" } else { "recoil" };
    let line = match result {
        Ok(line) => line.to_owned(),
        Err(reason) => format!("ev={event} refused reason={reason}"),
    };
    crate::pvplog::line(if fall { "fall_rx" } else { "recoil_rx" }, &line);
    m.log(&line);
}

pub(super) fn after(m:&Mod, fall:bool, baseline:Result<Check, Reason>) {
    report_result(m, fall, baseline.and_then(|c| decide(m,c,None)));
}

// Mark the existing slot before draining events, not after publishing poses.
// The next frame gives the renderer a chance to write a new assignment.
pub(crate) fn begin_frame() {
    let mut g = gate();
    g.later_frame = g.pending.is_some();
}

// One bounded slot; take it before any lookup or native. Never replay damage.
pub(crate) fn finish(m:&Mod, view:&View) {
    let pending = gate().take_later();
    if let Some((c, check)) = pending { finish_pending(m, view, c, check); }
    let recoil = gate().recoil.take();
    if let Some(r) = recoil && r.tick(m, Instant::now()) {
        gate().recoil = Some(r);
    }
}

fn finish_pending(m: &Mod, view: &View, c: Check, check: Recheck) {
    let result = (|| {
        c.fresh(Instant::now())?;
        if !view.players.contains_key(&c.from) || !view.states.get(&c.from)
            .is_some_and(|(s,_)| s.flags & larp_net::flags::DEAD == 0 && s.health > 0)
        { return Err("peer-life"); }
        if puppets::ped_of(c.from) != Some(c.actor) || !world::exists(m,c.actor) { return Err("actor-changed"); }
        decide(m,c,Some((check, view)))
    })();
    if !matches!(result, Ok("ev=recoil pending reason=replay")) {
        report_result(m,c.delta.is_some(),result);
    }
}

#[test]
fn reaction_frames_require_a_local_loss_on_this_pair_and_life() {
    let t = Instant::now();
    let actor = Guid { low: 2, high: 1 };
    let me = Guid { low: 1, high: 1 };
    let other = Guid { low: 2, high: 2 };
    let mut g = Gate::default();
    g.rearm(Some(me), t);
    g.swings.insert(2, (actor,t,t));
    let hit = Impact::hit(1, ImpactKind::Melee, 30, world::UNARMED, [0.;3]);
    let now = t + Duration::from_millis(800);
    let frame = now - Duration::from_millis(150);
    let contact = proposal(&mut g, me, 2, Some(actor), &hit, now).unwrap();
    assert!(!g.shows_hit(me, 2, actor, frame, now));
    g.visual = Some(contact);
    g.new_hit = true;
    assert!(g.counter(me, 2, actor, now));
    assert!(!g.counter(me, 3, actor, now));
    g.take_later();
    assert!(!g.counter(me, 2, actor, now));
    assert!(g.shows_hit(me, 2, actor, frame, now));
    assert!(!g.shows_hit(me, 2, actor, t, now));
    assert!(!g.shows_hit(me, 3, actor, frame, now));
    assert!(!g.shows_hit(me, 2, other, frame, now));
    assert!(!g.shows_hit(me, 2, actor, now, now + Duration::from_millis(450)));
    let tail = now + Duration::from_millis(450);
    assert!(g.shows_hit(me, 2, actor, tail, tail + Duration::from_millis(50)));
    let ms = Duration::from_millis;
    assert_eq!(g.visual_weight(me, 2, actor, tail, now + ms(580)), 1.);
    let last = now + STANDING - ms(10);
    assert_eq!(g.visual_weight(me, 2, actor, last, now + STANDING), 1.);
    assert_eq!(g.visual_weight(me, 2, actor, last, now + STANDING + ms(60)), 0.5);
    assert_eq!(g.visual_weight(me, 2, actor, last, now + STANDING + ms(120)), 0.);
    assert_eq!(g.visual_weight(me, 2, actor, now + STANDING, now + STANDING), 0.);
    g.visual_cut = Some(now + ms(30));
    assert_eq!(g.visual_weight(me, 2, actor, now, now + ms(90)), 0.5);
    assert_eq!(g.visual_weight(me, 2, actor, now, now + ms(160)), 0.);
    assert_eq!(g.visual_weight(me, 2, actor, now + ms(40), now + ms(45)), 0.);
    g.rearm(Some(me), now);
    assert!(!g.shows_hit(me, 2, actor, frame, now));
}

#[test]
fn only_continuous_reaction_frames_can_finish_a_long_standing_hit() {
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    let actor = Guid { low: 2, high: 1 };
    let me = Guid { low: 1, high: 1 };
    let mut g = Gate::default();
    g.rearm(Some(me), t);
    g.swings.insert(2, (actor,t,t));
    let hit = Impact::hit(1, ImpactKind::Melee, 10, world::UNARMED, [0.;3]);
    g.visual = Some(proposal(&mut g, me, 2, Some(actor), &hit, t).unwrap());
    assert_eq!(g.visual_weight(me, 2, actor, at(710), at(720)), 0.);
    for ms in (450..=1050).step_by(50) {
        assert_eq!(g.visual_weight(me, 2, actor, at(ms), at(ms + 5)), 1., "frame {ms}");
        assert_eq!(g.visual_weight(me, 2, actor, at(ms - 60), at(ms + 5)), 1.);
        assert_eq!(g.visual_weight(me, 2, actor, at(ms), at(ms + 25)), 1.);
        assert_eq!(g.visual_weight(me, 2, actor, at(ms), at(ms + 49)), 1.);
    }
    assert_eq!(g.visual_weight(me, 3, actor, at(1100), at(1105)), 0.);
    assert_eq!(g.visual_weight(me, 2, actor, at(1050), at(1130)), 1.);
    assert_eq!(g.visual_weight(me, 2, actor, at(1190), at(1195)), 0.);
    g.visual_cut = Some(at(1070));
    assert_eq!(g.visual_weight(me, 2, actor, at(1080), at(1085)), 0.);
    assert_eq!(g.visual_weight(me, 2, actor, at(1050), at(1130)), 0.5);
    assert_eq!(g.visual_weight(me, 2, actor, at(1050), at(1190)), 0.);
    g.visual_cut = None;
    for ms in [1100, 1150, 1195] {
        assert_eq!(g.visual_weight(me, 2, actor, at(ms), at(ms)), 1.);
    }
    assert_eq!(g.visual_weight(me, 2, actor, at(1200), at(1200)), 0.);
    g.rearm(Some(me), at(1200));
    assert_eq!(g.visual_weight(me, 2, actor, at(1100), at(1200)), 0.);
}

#[test]
fn a_shove_consumes_the_checked_combo_without_refreshing_it() {
    let mut g = Gate::default();
    let ped = Guid { low: 1, high: 2 };
    let actor = Guid { low: 3, high: 4 };
    let start = Instant::now();
    g.rearm(Some(ped), start);
    let cue = start + Duration::from_secs(3);
    let alive = cue + Duration::from_secs(1);
    let now = alive + Duration::from_secs(1);
    g.swings.insert(7, (actor,cue,cue));
    assert!(g.cue(7, Some(actor), true, false, alive).is_some());
    let c = Check { ped, actor, from: 7, cue, alive, received: now,
        contact: Vector3::new(0.,0.,0.), delta: Some([0.;3]), hp: 0 };
    // A changed third field invalidates a snapshot, not the newer cue.
    assert!(!g.take_shove(&Check { alive: cue, ..c }, alive));
    assert_eq!(g.swings.get(&7), Some(&(actor,cue,alive)));
    assert!(g.take_shove(&c, now));
    assert!(g.cue(7, Some(actor), true, true, now).is_none());
    assert!(!g.take_shove(&c, now));
}

#[test]
fn a_swings_cue_stands_for_the_blows_of_its_combo() {
    let t = Instant::now();
    let ms = Duration::from_millis;
    let a = Guid { low: 4, high: 1 };
    let b = Guid { low: 5, high: 1 };
    let swung = |g: &mut Gate| { g.swings.insert(1,(a,t,t)); };
    let mut g = Gate::default();
    // No swing told: no cue.
    assert_eq!(g.cue(1,Some(a),true,true,t),None);
    // Two blows that only hurt, then one with a fall, 1.3 s and 0.7 s apart:
    // the fall has the swing's time and the blow before it.
    swung(&mut g);
    assert_eq!(g.cue(1,Some(a),true,false,t+ms(800)),Some((a,t,t)));
    assert_eq!(g.cue(1,Some(a),true,false,t+ms(2100)),Some((a,t,t+ms(800))));
    assert_eq!(g.cue(1,Some(a),true,true,t+ms(2800)),Some((a,t,t+ms(2100))));
    // The fall took it.
    assert_eq!(g.cue(1,Some(a),true,true,t+ms(2900)),None);
    // A pause longer than a combo's ends it.
    swung(&mut g);
    assert!(g.cue(1,Some(a),true,false,t+ms(1500)).is_some());
    assert_eq!(g.cue(1,Some(a),true,true,t+ms(3001)),None);
    // A blow that hurt nothing, or from another body, does not keep it.
    swung(&mut g);
    assert!(g.cue(1,Some(a),false,false,t+ms(100)).is_some());
    assert_eq!(g.cue(1,Some(a),true,true,t+ms(200)),None);
    swung(&mut g);
    assert!(g.cue(1,Some(b),true,false,t+ms(100)).is_some());
    assert_eq!(g.cue(1,Some(a),true,true,t+ms(200)),None);
}

#[test]
fn respawn_and_per_sender_limits_are_inclusive() {
    let t=Instant::now();
    let mut g=Gate{since:Some(t),..Default::default()};
    let s=Duration::from_secs;
    assert!(!g.reserve(1,t+s(1)));
    assert!(g.reserve(1,t+s(2)));
    assert!(!g.reserve(2,t+s(2)));
    assert!(g.reserve(2,t+s(3)));
    assert!(!g.reserve(1,t+s(4)));
    assert!(g.reserve(1,t+s(5)));
    assert!(!Gate::default().ready(1,t+s(20)));
}

#[test]
fn a_damaging_fall_uses_local_separation_without_inventing_a_push() {
    let actor = Vector3::new(1., 2., 3.);
    let player = Vector3::new(1., 1., 3.);
    assert_eq!(away(actor, player, 0.2), Some([0., -0.2]));
    assert_eq!(away(player, actor, 3.), Some([0., 2.]));
    assert_eq!(away(actor, actor, 1.), None);
    assert_eq!(away(actor, player, 0.), None);
    assert_eq!(away(actor, player, f32::NAN), None);
}

#[test]
fn fall_only_uses_finite_bounded_horizontal_motion() {
    assert_eq!(push([f32::NAN,0.,0.]),None);
    assert_eq!(push([0.,0.,-6.]),None);
    assert_eq!(push([10.,0.,1.]),Some([2.,0.,0.]));
    assert_eq!(push([0.,0.,0.]),Some([0.;3]));
}

#[test]
fn reconnect_same_body_and_same_session_grace_are_distinct() {
    let t = Instant::now();
    let ms = Duration::from_millis;
    let body = Some(Guid { low: 3, high: 1 });
    let mut g = Gate::default();
    g.rearm(body, t);
    assert!(g.reserve(1,t+ms(2000)));
    g.rearm(None,t+ms(2100));
    g.rearm(body,t+ms(2200));
    assert!(!g.ready(2,t+ms(4199)));
    assert!(g.ready(2,t+ms(4200)));
    assert!(!g.ready(1,t+ms(4200)));
    assert!(g.ready(1,t+ms(5000)));
    let mut next = Gate::default();
    next.rearm(body,t+ms(2200));
    assert!(next.ready(1,t+ms(4200)));
}

#[test]
fn delayed_onset_needs_continuous_matching_blame() {
    let t = Instant::now();
    let ms = Duration::from_millis;
    let a = Guid { low: 1, high: 1 };
    let b = Guid { low: 2, high: 1 };
    let v = Vector3::new(0.,0.,0.);
    let sample = |actor,body,id,end,loss| {
        let mut o = Observation::default();
        for (at,blame) in [(0,Some(Some(false))), (125,None)] {
            let old = std::mem::take(&mut o);
            o.observe(old,a,b,1,t+ms(at),v,false,blame);
        }
        let old = std::mem::take(&mut o);
        o.observe(old,actor,body,id,t+ms(end),v,true,loss)
    };
    assert!(sample(a,b,1,250,None).is_some());
    assert!(sample(a,b,1,251,None).is_none());
    assert!(sample(a,b,2,240,None).is_none());
    assert!(sample(b,b,1,240,None).is_none());
    assert!(sample(a,a,1,240,None).is_none());
    assert!(sample(a,b,1,240,Some(Some(true))).is_none());
    assert!(sample(a,b,1,240,Some(None)).is_none());
}

#[test]
fn one_later_decision_has_two_independent_deadlines() {
    let t = Instant::now();
    let ms = Duration::from_millis;
    let ped = Guid { low: 3, high: 1 };
    let c = Check { ped, actor: Guid {low:4,high:1}, from:1, cue:t, alive:t,
        received:t+ms(1350), contact:Vector3::new(0.,0.,0.), delta:Some([0.;3]), hp:30 };
    let mut g = Gate { pending:Some((c, Recheck::Pose)), ..Default::default() };
    assert!(g.take_later().is_none());
    g.later_frame = true;
    let (first, check) = g.take_later().unwrap();
    assert_eq!(check, Recheck::Pose);
    assert!(first.fresh(t+ms(1500)).is_ok());
    assert!(g.take_later().is_none());
    assert_eq!(first.fresh(t+ms(1501)),Err("cue-age"));
    assert_eq!(Check{received:t,..c}.fresh(t+ms(151)),Err("deadline"));
    g.pending = Some((c, Recheck::Loss));
    g.later_frame = true;
    g.new_damage();
    assert!(g.pending.is_none() && !g.later_frame);
    g.pending = Some((c, Recheck::Pose));
    g.new_damage();
    assert!(g.pending.is_some());
    g.rearm(None,t);
    assert!(g.pending.is_none());
}
