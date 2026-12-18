//! Private paired gestures. Only the player who accepts walks after the asker.
//! Each client directs its own character and sends the usual movement and pose.
use crate::pose::gesture_pose::{self, KISS_SECONDS, Motion, Preparation};
use crate::{
    game_interaction as interaction, game_prompt as prompt, list_menu, pad_source, pose, puppets,
    ui, walk, world,
};
use larp_mod_api::{Guid, Mod, Vector3, game, pad, vk};
use larp_net::proto::{GESTURE_WAIT, Gesture, GestureAction, GestureNotice};
use larp_net::{Client, Event, PlayerState, View, flags};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Partner {
    id: u32,
    me: Guid,
    ped: Guid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Asked,
    Incoming,
    Accepted,
    Preparing,
    Ready,
    Playing,
}

impl Phase {
    fn active(self) -> bool {
        matches!(self, Self::Preparing | Self::Ready | Self::Playing)
    }
}

#[derive(Clone, Copy)]
struct Pair {
    partner: Partner,
    kind: Gesture,
    token: u64,
    since: Instant,
    phase: Phase,
    asker: bool,
}

impl Pair {
    fn matches(self, from: u32, token: u64, kind: Gesture, now: Instant) -> bool {
        self.partner.id == from
            && self.token == token
            && self.kind == kind
            && now.saturating_duration_since(self.since) < GESTURE_WAIT
    }

    fn prepare(&mut self, from: u32, token: u64, kind: Gesture, now: Instant) -> bool {
        if !matches!(self.phase, Phase::Asked | Phase::Accepted)
            || !self.matches(from, token, kind, now)
        {
            return false;
        }
        self.since = now;
        self.phase = Phase::Preparing;
        true
    }

    fn ready(&mut self) -> bool {
        if self.phase != Phase::Preparing {
            return false;
        }
        self.phase = Phase::Ready;
        true
    }

    fn start(&mut self, from: u32, token: u64, kind: Gesture, now: Instant) -> bool {
        if !self.matches(from, token, kind, now) {
            return false;
        }
        match self.phase {
            // A server or partner without the preparation step starts directly.
            Phase::Asked | Phase::Accepted => self.since = now,
            Phase::Ready => {}
            _ => return false,
        }
        self.phase = Phase::Playing;
        true
    }
    fn stop(self, c: &Client) {
        c.gesture(self.partner.id, self.token, GestureAction::Stop);
    }
}

// The same row supplies both the game's label and the action sent on confirm.
// Only consume one navigation event per frame, even when a pad also drives
// the game's menu controls.
type Row = (&'static str, GestureAction);

fn choices(reply: Option<Gesture>) -> [Row; 2] {
    use GestureAction::*;
    match reply {
        None => [
            ("Kiss", Invite(Gesture::Kiss)),
            ("Hold hands", Invite(Gesture::HoldHands)),
        ],
        Some(kind) => [
            (
                match kind {
                    Gesture::Kiss => "Accept kiss",
                    Gesture::HoldHands => "Hold hands and follow",
                },
                Accept,
            ),
            ("Decline", Stop),
        ],
    }
}

struct Menu {
    partner: Partner,
    rows: [Row; 2],
    generation: u64,
    selected: usize,
    opened: Instant,
    released: bool,
}

impl Menu {
    fn open(m: &Mod, partner: Partner, reply: Option<Gesture>, now: Instant) -> Option<Self> {
        let rows = choices(reply);
        if let Err(why) = list_menu::open(m, &rows.map(|r| r.0.to_owned()), 0, None) {
            m.log(&format!("gestures: {why}"));
            ui::notify(m, "The interaction menu could not open.", 2500);
            return None;
        }
        let generation = list_menu::generation()?;
        ui::notify(
            m,
            "Scroll, Tab or D-pad to choose. Enter / A selects. Backspace / B cancels.",
            3500,
        );
        Some(Self {
            partner,
            rows,
            generation,
            selected: 0,
            opened: now,
            released: false,
        })
    }

    fn input(&mut self, scroll: i32, confirm: bool, back: bool) -> Option<GestureAction> {
        if back {
            return Some(GestureAction::Stop);
        }
        if scroll != 0 {
            self.selected = (self.selected as i32 - scroll.signum())
                .rem_euclid(self.rows.len() as i32) as usize;
            return None;
        }
        confirm.then_some(self.rows[self.selected].1)
    }

    fn pressed(&mut self, m: &Mod, now: Instant) -> Option<GestureAction> {
        if !crate::controller::foreground() {
            self.released = false;
            return None;
        }
        let wheel = ui::take_wheel_notches();
        let scroll = if wheel != 0 {
            wheel
        } else {
            i32::from(pad_source::pressed(m, pad::UP | pad::DOWN) || m.key_pressed(vk::TAB))
        };
        // An interaction or a held confirm must never accept a new offer.
        let confirm = self.released
            && now.saturating_duration_since(self.opened) >= Duration::from_millis(180)
            && (m.key_pressed(vk::ENTER) || pad_source::pressed(m, pad::A));
        self.released =
            !m.key_down(vk::ENTER) && pad_source::sample(m).is_none_or(|p| p.buttons & pad::A == 0);
        let back = m.key_pressed(vk::ESCAPE) || cancelled(m);
        let action = self.input(scroll, confirm, back);
        list_menu::highlight(m, self.selected);
        action
    }
}

fn cancelled(m: &Mod) -> bool {
    m.key_pressed(vk::BACK) || crate::controller::pressed(m, "b")
}

// Movement is issued on the accepting player's own client only. The asker
// keeps normal movement controls. Never steer from the delayed replica.
#[derive(Clone, Copy)]
struct Goal {
    at: Vector3,
    slot: Vector3,
    velocity: [f32; 2],
    heading: f32,
    pace: f32,
}

impl Goal {
    fn speed(self) -> f32 {
        self.velocity[0].hypot(self.velocity[1])
    }

    fn walk_speed(self, here: Vector3) -> f32 {
        let [vx, vy] = self.velocity;
        let speed = self.speed();
        let along = (vx * (self.slot.x - here.x) + vy * (self.slot.y - here.y)) / speed.max(0.01);
        walk::target_speed_mps(&walk::LocoSettings::DEFAULT, speed, along)
    }
}

// In the short story kiss the roots were 34–41 cm apart at contact.
// Leave space to settle without stepping back out of an existing kiss.
const KISS_GAP: std::ops::RangeInclusive<f32> = 0.34..=0.44;
const KISS_TARGET: f32 = 0.40;
const STANDING_GAP: f32 = 0.68;
const WALKING_GAP: f32 = 0.62;

// The last packet and the interpolated character can reach the same
// spot on different frames. Let either confirm the step, within reach
// on both views. Keep the existing distance limit for an active kiss.
fn kiss_in_reach(shown: f32, reported: f32, t: f32) -> bool {
    if ![shown, reported]
        .into_iter()
        .all(|d| (0.05..=1.).contains(&d))
    {
        return false;
    }
    if KISS_GAP.contains(&shown) || KISS_GAP.contains(&reported) {
        return true;
    }
    t >= 0.75 && shown.min(reported) <= 0.72
}

// Check each player's own turn. A nearby partner can still be behind
// the player or on the wrong side for the hand they will offer.
fn facing_partner(kind: Gesture, asker: bool, delta: [f32; 2], heading: f32) -> bool {
    let offset = match kind {
        Gesture::Kiss => 0.,
        Gesture::HoldHands if asker => 90.,
        Gesture::HoldHands => -90.,
    };
    delta[0].hypot(delta[1]) >= 0.1
        && walk::heading_delta_deg(heading, walk::heading_of(delta) + offset).abs() <= 25.
}

fn turn_rate(leader: &PlayerState, previous: Option<&PlayerState>) -> f32 {
    let Some(last) = previous else { return 0. };
    let ms = leader.time.wrapping_sub(last.time);
    if !(20..=200).contains(&ms) || !last.heading.is_finite() {
        return 0.;
    }
    let radians = walk::heading_delta_deg(last.heading, leader.heading).to_radians();
    (radians * 1000. / ms as f32).clamp(-3., 3.)
}

fn goal(
    kind: Gesture,
    here: Vector3,
    leader: &PlayerState,
    age: f32,
    t: f32,
    turn: f32,
) -> Option<Goal> {
    let [x, y, z] = leader.pos;
    let [vx, vy, _] = leader.velocity;
    let distance = (x - here.x).hypot(y - here.y);
    let speed = vx.hypot(vy);
    if !(0.05..=2.).contains(&distance)
        || (z - here.z).abs() > 0.65
        || ![z, here.z, leader.heading, speed]
            .iter()
            .all(|n| n.is_finite())
        || speed > 5.
        || !(0.0..=0.35).contains(&age)
    {
        return None;
    }
    let facing = walk::heading_of([x - here.x, y - here.y]);
    if kind == Gesture::Kiss {
        if KISS_GAP.contains(&distance) || t >= 1.3 || speed > 0.65 {
            return None;
        }
        let k = KISS_TARGET / distance;
        let at = Vector3::new(x + (here.x - x) * k, y + (here.y - y) * k, z);
        return Some(Goal {
            at,
            slot: at,
            velocity: [0.; 2],
            heading: facing.rem_euclid(360.),
            pace: 1.,
        });
    }

    // Give the asker time to turn side by side before using their heading.
    let moving = speed > 0.30;
    let heading = if !moving && t < 0.5 {
        facing - 90.
    } else {
        leader.heading
    };
    // The outside hand has to travel farther in a turn. Predict the
    // leader's right side using the same short lead as their position.
    let lag = if moving { age.min(0.12) } else { 0. };
    let turn = if moving { turn } else { 0. };
    let yaw = heading.to_radians() + turn * lag;
    let (s, c) = yaw.sin_cos();
    // The pair settles closer once in stride. Use the same radius for
    // the destination and for the extra distance around a corner.
    let stride = ((speed - 0.30) / 0.90).clamp(0., 1.);
    let radius = STANDING_GAP + (WALKING_GAP - STANDING_GAP) * stride;
    let side_velocity = [vx - s * radius * turn, vy + c * radius * turn];
    let center = Vector3::new(x + vx * lag, y + vy * lag, z);
    // On sharp turns, walk around the other player in short arcs instead
    // of taking a straight path through them.
    let bearing = (here.y - center.y).atan2(here.x - center.x);
    let delta = walk::heading_delta_deg(bearing.to_degrees(), yaw.to_degrees());
    let arc = bearing + delta.clamp(-35., 35.).to_radians();
    let slot = Vector3::new(
        center.x + arc.cos() * radius,
        center.y + arc.sin() * radius,
        z,
    );
    let gap = (slot.x - here.x).hypot(slot.y - here.y);
    let lead = if moving && delta.abs() <= 35. {
        // A straight walk needs a target beyond the game's braking range.
        // On the inside of a turn the leader can walk around a nearly
        // stationary partner. Shorten the order as that spot slows down.
        let forward = (vx * side_velocity[0] + vy * side_velocity[1]) / (speed * speed);
        2.4 / speed * forward.clamp(0., 1.)
    } else {
        0.
    };
    let at = Vector3::new(slot.x + vx * lead, slot.y + vy * lead, z);
    if !moving && gap < 0.035 {
        return None;
    }
    let pace = if moving && (speed > 1.85 || gap > 0.65) {
        2.
    } else {
        1.
    };
    Some(Goal {
        at,
        slot,
        velocity: if moving { side_velocity } else { [0.; 2] },
        heading: heading.rem_euclid(360.),
        pace,
    })
}

// A successful task dispatch doesn't guarantee a player-controlled ped walked.
// Only make up the part of this frame's horizontal step the game missed.
// Never copy the partner's height or snap the player to a network position.
fn catch_up(previous: Vector3, here: Vector3, goal: Goal, dt: f32) -> Option<Vector3> {
    let dx = goal.slot.x - here.x;
    let dy = goal.slot.y - here.y;
    let gap = dx.hypot(dy);
    if !(0.035..=2.75).contains(&gap) || !dt.is_finite() || dt <= 0. || dt > 0.15 {
        return None;
    }
    let travelled = (((here.x - previous.x) * dx + (here.y - previous.y) * dy) / gap).max(0.);
    // The slot's velocity is only useful along the missing step. A player
    // ahead of the slot should slow down and let it come to them.
    let [vx, vy] = goal.velocity;
    let closing = (vx * dx + vy * dy) / gap;
    let speed = if goal.speed() > 0.3 {
        (closing + gap * 5.).clamp(0., 3.8)
    } else {
        (gap * 5.).clamp(0.35, 3.8)
    };
    // Allow a full walking step at 20 FPS without making up a long stall.
    let step = (speed * dt.min(0.05) - travelled)
        .min(0.14)
        .min(gap - 0.025);
    if step <= 0.0001 {
        return None;
    }
    Some(Vector3::new(
        here.x + dx * (step / gap),
        here.y + dy * (step / gap),
        here.z,
    ))
}

struct Step {
    me: Guid,
    to: Goal,
    sent: Instant,
}

impl Step {
    fn refresh(&self, next: Goal, now: Instant, status: impl FnOnce() -> Option<i32>) -> bool {
        let age = now.saturating_duration_since(self.sent);
        let moving = self.to.speed() > 0.3 && next.speed() > 0.3;
        let change = walk::heading_delta_deg(self.to.heading, next.heading).abs();
        age >= Duration::from_millis(if moving { 900 } else { 450 })
            || (age >= Duration::from_millis(120)
                && (self.to.at.distance(next.at) > if moving { 1.2 } else { 0.16 }
                    || change > 15.
                    || self.to.pace != next.pace
                    // A correction can carry the follower after the go-to ended.
                    // Use the same task liveness check as the ordinary walk planner.
                    || (moving && status().is_some_and(|s| s >= 3))))
    }
}

fn steering(m: &Mod) -> bool {
    b"WASD".iter().any(|&key| m.key_down(u32::from(key)))
        || pad_source::sample(m).is_some_and(|p| p.left_x.hypot(p.left_y) > 0.3)
}

#[derive(Default)]
struct State {
    pair: Option<Pair>,
    prompt: Option<(Partner, i32)>,
    menu: Option<Menu>,
    cancel: Option<i32>,
    cancel_failed: bool,
    walk: Option<Step>,
    previous: Option<(Vector3, Instant)>,
    pose_at: Option<Instant>,
    unfitted: Option<Instant>,
    retry: Option<Instant>,
    next_ask: Option<Instant>,
    switch_at: Option<Instant>,
    preparation: Preparation,
    motion: Option<Motion>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
// The resource input pass runs after this tick under its own lock.
static CHOOSING: AtomicBool = AtomicBool::new(false);
pub(crate) fn choosing() -> bool {
    CHOOSING.load(Ordering::Relaxed)
}

static TOKEN: AtomicU64 = AtomicU64::new(1);

// Two fresh clients can both send their first invitation at once.
// The server keeps the first one and ends the other by token. Include
// the recipient so its rejection cannot erase the winning invitation.
fn next_token(recipient: u32) -> u64 {
    (u64::from(recipient) << 32) | (TOKEN.fetch_add(1, Ordering::Relaxed) & u64::from(u32::MAX))
}

/// Whether a pending offer must be declined now: only an incoming ask that
/// this player hasn't answered yet, once asks are switched off. Our own asks
/// and gestures already accepted or under way are left alone.
fn drops_offer(asks_on: bool, pair: Option<Pair>) -> bool {
    !asks_on && pair.is_some_and(|p| !p.asker && p.phase == Phase::Incoming)
}

fn can_receive(pair: Option<Pair>, sender: Partner, token: u64) -> bool {
    pair.is_none_or(|p| p.phase == Phase::Asked && p.partner == sender && p.token != token)
}

fn can_reach(a: Vector3, b: Vector3) -> bool {
    (0.25..=1.55).contains(&(a.x - b.x).hypot(a.y - b.y)) && (a.z - b.z).abs() <= 0.4
}

// The last packet can say "on foot" while the visible character is
// still seated. Require agreement before showing or keeping a prompt.
fn both_on_foot(s: &PlayerState, me: Option<bool>, partner: Option<bool>) -> bool {
    me == Some(false)
        && partner == Some(false)
        && s.vehicle == 0
        && s.seat_parent == 0
        && s.seat == larp_net::proto::NO_SEAT
        && s.flags & (flags::IN_VEHICLE | flags::DRIVER) == 0
}

fn compatible_motion(state: u16, holding: bool) -> bool {
    let stop = flags::DEAD | flags::RAGDOLL | flags::JUMPING | flags::CLIMBING | flags::SHOOTING;
    state & stop == 0 && (holding || state & (flags::IN_AIR | flags::SPRINTING) == 0)
}

fn nearby(
    m: &Mod,
    v: &View,
    me: Guid,
    here: Vector3,
    id: u32,
    pair: Option<Pair>,
) -> Option<(Partner, Vector3)> {
    let (s, at) = v.states.get(&id)?;
    let holding = pair.is_some_and(|p| p.phase == Phase::Playing && p.kind == Gesture::HoldHands);
    if !v.players.contains_key(&id)
        || Some(id) == v.id
        || at.elapsed() > Duration::from_secs(1)
        || s.health == 0
        || !compatible_motion(s.flags, holding)
        || !((here.x - s.pos[0]).hypot(here.y - s.pos[1]) <= 2. && (here.z - s.pos[2]).abs() <= 0.7)
    {
        return None;
    }
    let ped = puppets::ped_of(id)?;
    if ped == me
        || !world::exists(m, ped)
        || !both_on_foot(s, game::in_any_vehicle(m, me), game::in_any_vehicle(m, ped))
    {
        return None;
    }
    let there = game::coords(m, ped)?;
    // During a walk the visible puppet can lag behind its sender.
    let active = pair.is_some_and(|p| p.phase.active());
    let limit = if active { 2.5 } else { 1.65 };
    (here.distance(there) <= limit && (here.z - there.z).abs() <= if active { 0.7 } else { 0.45 })
        .then_some((Partner { id, me, ped }, there))
}

impl State {
    fn dismiss(&mut self, m: &Mod) {
        if let Some((_, handle)) = self.prompt.take() {
            interaction::remove(m, handle)
        }
        CHOOSING.store(false, Ordering::Relaxed);
        if let Some(menu) = self.menu.take()
            && list_menu::generation() == Some(menu.generation)
        {
            list_menu::close(m);
        }
        self.cancel_failed = false;
        if let Some(h) = self.cancel.take() {
            prompt::delete(m, h)
        }
    }
    fn finish(&mut self, m: &Mod, c: Option<&Client>) {
        if let Some(pair) = self.pair.take()
            && let Some(client) = c
        {
            pair.stop(client)
        }
        self.dismiss(m);
        self.release_walk(m);
        self.previous = None;
        self.pose_at = None;
        self.unfitted = None;
        self.preparation = Preparation::default();
        self.motion = None;
        self.switch_at = Some(Instant::now());
        gesture_pose::clear();
    }

    fn receive(&mut self, m: &Mod, c: &Client, v: &View, event: &Event, now: Instant) {
        let Event::Gesture {
            from,
            token,
            notice,
            received,
        } = *event
        else {
            return;
        };
        match notice {
            GestureNotice::Offered(kind) => {
                let partner = game::player_ped(m)
                    .and_then(|me| nearby(m, v, me, game::coords(m, me)?, from, None));
                let Some((partner, _)) = partner.filter(|(who, _)| {
                    crate::gesture_asks::shows_asks(crate::gesture_asks::on())
                        && can_receive(self.pair, *who, token)
                        && !list_menu::is_open()
                        && now.saturating_duration_since(received) < GESTURE_WAIT
                }) else {
                    c.gesture(from, token, GestureAction::Stop);
                    return;
                };
                self.dismiss(m);
                self.pair = Some(Pair {
                    partner,
                    kind,
                    token,
                    phase: Phase::Incoming,
                    asker: false,
                    since: received,
                });
                let who = &v.players[&from].name;
                let wants = match kind {
                    Gesture::Kiss => "for a kiss",
                    Gesture::HoldHands => "to hold hands",
                };
                ui::notify(m, &format!("{who} asked {wants}."), 4500);
            }
            GestureNotice::Prepare(kind) | GestureNotice::Started(kind) => {
                let Some(p) = &mut self.pair else { return };
                let prepare = matches!(notice, GestureNotice::Prepare(_));
                let ready = p.phase == Phase::Ready;
                let changed = if prepare {
                    p.prepare(from, token, kind, now)
                } else {
                    p.start(from, token, kind, now)
                };
                if !changed {
                    return;
                }
                if now.saturating_duration_since(received) >= Duration::from_secs(1) {
                    return self.finish(m, Some(c));
                }
                if ready {
                    // Both clients have the pose. Use receipt time so a delayed
                    // game tick does not add another frame of skew.
                    self.pose_at = Some(received);
                    return;
                }
                let msg = match kind {
                    Gesture::Kiss => "Kiss accepted. Stand still while you line up.",
                    Gesture::HoldHands if p.asker => "Holding hands. You lead.",
                    Gesture::HoldHands => "Holding hands. You'll follow as they walk.",
                };
                self.dismiss(m);
                self.retry = None;
                ui::notify(m, msg, 2200);
            }
            GestureNotice::Ended => {
                if let Some(p) = self.pair
                    && p.partner.id == from
                    && p.token == token
                {
                    if p.phase == Phase::Playing && p.kind == Gesture::HoldHands {
                        m.log("gestures: hand hold ended by partner or server");
                    }
                    if p.phase.active() && self.pose_at.is_none() {
                        ui::notify(
                            m,
                            "The interaction ended before both players were ready.",
                            2500,
                        );
                    } else if !p.phase.active() {
                        let ended = match p.kind {
                            Gesture::Kiss => "Kiss request ended.",
                            Gesture::HoldHands => "Hand-holding request ended.",
                        };
                        ui::notify(m, ended, 2000)
                    }
                    self.finish(m, None);
                }
            }
        }
    }

    fn choose(
        &mut self,
        m: &Mod,
        c: &Client,
        p: Partner,
        at: Vector3,
        here: Vector3,
        now: Instant,
    ) {
        let response = self.pair.map(|pair| pair.kind);
        if let Some(menu) = &mut self.menu {
            if menu.partner != p || list_menu::generation() != Some(menu.generation) {
                return self.finish(m, Some(c));
            }
            let Some(action) = menu.pressed(m, now) else {
                return;
            };
            self.dismiss(m);
            let kind = match (action, self.pair) {
                (GestureAction::Invite(kind), None) => kind,
                (GestureAction::Accept, Some(pair))
                    if pair.phase == Phase::Incoming && crate::gesture_asks::on() =>
                {
                    pair.kind
                }
                _ => return self.finish(m, Some(c)),
            };
            if !can_reach(here, at) {
                ui::notify(m, "Stand a little closer on level ground.", 2400);
                return;
            }
            if let Some(pair) = &mut self.pair {
                pair.phase = Phase::Accepted;
                c.gesture(p.id, pair.token, action);
            } else {
                let token = next_token(p.id);
                c.gesture(p.id, token, action);
                self.pair = Some(Pair {
                    partner: p,
                    phase: Phase::Asked,
                    asker: true,
                    kind,
                    token,
                    since: now,
                });
                self.next_ask = Some(now + Duration::from_secs(4));
                let sent = match kind {
                    Gesture::Kiss => "Kiss request sent.",
                    Gesture::HoldHands => "Asked to hold hands.",
                };
                ui::notify(m, sent, 2000);
            }
            return;
        }
        if list_menu::is_open() {
            self.dismiss(m);
            return;
        }
        if self
            .prompt
            .is_some_and(|(who, h)| who != p || !interaction::live(m, h))
        {
            self.dismiss(m)
        }
        if self.prompt.is_none() && self.retry.is_none_or(|t| now >= t) {
            self.retry = Some(now + Duration::from_millis(450));
            let words = match response {
                None => "Interact",
                Some(Gesture::Kiss) => "Respond to kiss",
                Some(Gesture::HoldHands) => "Respond to holding hands",
            };
            self.prompt = interaction::on(m, p.ped, words).map(|id| (p, id));
            return;
        }
        if let Some((_, h)) = self.prompt
            && interaction::completed(m, h)
        {
            self.dismiss(m);
            self.menu = Menu::open(m, p, response, now);
            CHOOSING.store(self.menu.is_some(), Ordering::Relaxed);
        }
    }

    fn release_walk(&mut self, m: &Mod) {
        if let Some(step) = self.walk.take()
            && game::player_ped(m) == Some(step.me)
            && game::in_any_vehicle(m, step.me) == Some(false)
            && world::can_take_task(m, step.me)
            && walk::script_task_status(m, step.me, walk::CMD_ID_GO_STRAIGHT)
                .is_some_and(|st| st < 3)
        {
            world::end_tasks(m, step.me);
        }
    }

    fn align(
        &mut self,
        m: &Mod,
        pair: Pair,
        here: Vector3,
        view: &View,
        now: Instant,
    ) -> Option<()> {
        let id = pair.partner.id;
        let (leader, seen) = view.states.get(&id)?;
        let me = pair.partner.me;
        let t = now.saturating_duration_since(pair.since).as_secs_f32();
        let delta = [leader.pos[0] - here.x, leader.pos[1] - here.y];
        let facing = walk::heading_of(delta);
        let speed = world::velocity_read(m, me)?;
        let moving = speed.x.hypot(speed.y) > 0.35;
        let manual = steering(m);
        let last = self.previous.replace((here, now));
        let next =
            (!pair.asker && !manual && (pair.kind == Gesture::HoldHands || self.pose_at.is_none()))
                .then(|| {
                    let previous = view.history.get(&id).and_then(|history| {
                        history
                            .iter()
                            .rev()
                            .map(|(s, _)| s)
                            .find(|s| s.seq != leader.seq)
                    });
                    let age = now.saturating_duration_since(*seen).as_secs_f32();
                    let delay = view
                        .player_rtt
                        .get(&id)
                        .map_or(0., |rtt| rtt.as_secs_f32() * 0.5);
                    goal(
                        pair.kind,
                        here,
                        leader,
                        age + delay.min(0.12),
                        t,
                        turn_rate(leader, previous),
                    )
                })
                .flatten();
        if let Some(to) = next {
            if world::is_jumping(m, me)
                || world::is_climbing(m, me)
                || world::is_vaulting(m, me)
                || world::is_swimming(m, me)
            {
                return None;
            }
            if world::is_in_air(m, me) || speed.z.abs() > 0.9 {
                // Skip steering across an uneven step. Never move a player
                // in the air or compensate for the missed step on landing.
                self.previous = None;
                return (pair.kind == Gesture::HoldHands && pair.phase == Phase::Playing)
                    .then_some(());
            }
            if (to.at.x - here.x).hypot(to.at.y - here.y) > 0.24 {
                if self.walk.as_ref().is_none_or(|step| {
                    step.refresh(to, now, || {
                        walk::script_task_status(m, me, walk::CMD_ID_GO_STRAIGHT)
                    })
                }) {
                    world::go_to_facing(m, me, to.at, to.pace, to.heading)?;
                    self.walk = Some(Step { me, to, sent: now });
                }
            } else {
                self.release_walk(m);
            }
            let walking = world::move_flags(m, me)
                & (flags::WALKING | flags::RUNNING | flags::SPRINTING)
                != 0;
            if pair.kind == Gesture::HoldHands && self.walk.is_some() && to.speed() > 0.3 {
                let blend =
                    walk::blend_for_speed(&walk::LocoSettings::DEFAULT, to.walk_speed(here));
                larp_mod_api::script::task::set_ped_desired_move_blend_ratio(m, me, blend);
            }
            // Give an active walk room to catch up through its own steps.
            // A stalled order still needs help even if the walking bit is set.
            let striding = pair.kind == Gesture::HoldHands && walking && moving;
            let slack = if striding { 0.35 } else { 0.14 };
            if let Some((before, stamp)) = last
                && (!walking || (to.slot.x - here.x).hypot(to.slot.y - here.y) > slack)
                && let Some(adjusted) = catch_up(
                    before,
                    here,
                    to,
                    now.saturating_duration_since(stamp).as_secs_f32(),
                )
            {
                world::set_coords_no_offset(m, me, adjusted)?;
                self.previous = Some((adjusted, now));
            }
            if striding && self.walk.is_some() && pair.phase == Phase::Playing {
                // The walk order already owns the turn. Overwriting heading
                // during a step rotates the feet away from the travel direction.
                return Some(());
            }
        } else {
            self.release_walk(m);
        }
        if manual || (moving && next.is_none()) || delta[0].hypot(delta[1]) < 0.1 {
            return Some(());
        }
        let target = match pair.kind {
            Gesture::Kiss => facing,
            Gesture::HoldHands if pair.asker && t > 0.45 => return Some(()),
            Gesture::HoldHands if pair.asker => facing + 90.,
            Gesture::HoldHands if t < 0.5 => facing - 90.,
            Gesture::HoldHands => leader.heading,
        };
        let yaw = world::heading(m, me)?;
        let diff = walk::heading_delta_deg(yaw, target);
        if diff.is_finite() && diff.abs() > 2. {
            world::set_heading(m, me, (yaw + diff.clamp(-12., 12.)).rem_euclid(360.))?;
        }
        Some(())
    }

    fn play(
        &mut self,
        m: &Mod,
        c: &Client,
        pair: Pair,
        v: &View,
        [here, there]: [Vector3; 2],
        now: Instant,
    ) -> Option<()> {
        let p = pair.partner;
        let t = now.saturating_duration_since(pair.since).as_secs_f32();
        let kiss = pair.kind == Gesture::Kiss;
        let gap = (here.x - there.x).hypot(here.y - there.y);
        if kiss
            && ((self.pose_at.is_none() && t >= 3.9)
                || self.pose_at.is_some_and(|at| {
                    now.saturating_duration_since(at).as_secs_f32() >= KISS_SECONDS
                }))
        {
            return None;
        }
        if kiss
            && (self.pose_at.is_some() || pair.phase == Phase::Ready)
            && (gap > 1.0 || steering(m))
        {
            return None;
        }
        if self.align(m, pair, here, v, now).is_none() {
            ui::notify(m, "Could not move into position.", 2400);
            return None;
        }
        let peer = &v.states.get(&p.id)?.0;
        if self.pose_at.is_none() {
            if kiss {
                let reported = (peer.pos[0] - here.x).hypot(peer.pos[1] - here.y);
                if !kiss_in_reach(gap, reported, t) {
                    if t < 1.4 {
                        return Some(());
                    }
                    m.log(&format!(
                        "gestures: kiss out of reach, shown {gap:.2} m, reported {reported:.2} m"
                    ));
                    ui::notify(m, "Move closer for a kiss.", 2400);
                    return None;
                }
            } else if gap > 0.94 {
                // Keep following while the accepting player steps alongside.
                return Some(());
            }
            if pair.phase == Phase::Preparing
                && !facing_partner(
                    pair.kind,
                    pair.asker,
                    [peer.pos[0] - here.x, peer.pos[1] - here.y],
                    world::heading(m, p.me)?,
                )
            {
                return Some(());
            }
        }

        // An idle transition can leave an arm unavailable for
        // several frames. Let the local pose settle before bending into it.
        if self.motion.is_none() {
            if t < 0.22 || self.retry.is_some_and(|next| next > now) {
                return Some(());
            }
            self.retry = Some(now + Duration::from_millis(90));
            let capture = if pose::sends(p.id, p.ped) || pose::fitting(m, v, p.id, p.ped) {
                self.preparation
                    .capture(m, p.me, p.ped, (!kiss).then_some(pair.asker))
            } else {
                Err("The other player's pose hasn't arrived. Try again.")
            };
            match capture {
                Ok(motion) => self.motion = Some(motion),
                Err(_) if t < 1.45 => return Some(()),
                Err(why) => {
                    m.log(&format!("gestures: {:?} setup failed. {why}", pair.kind));
                    ui::notify(m, why, 3000);
                    return None;
                }
            }
        }
        // Never publish one half while the other client is still lining up.
        // Keep aligning and checking both characters while waiting for Started.
        if pair.phase != Phase::Playing {
            if self.pair.as_mut()?.ready() {
                c.gesture(p.id, pair.token, GestureAction::Ready);
            }
            return Some(());
        }
        let elapsed = now.saturating_duration_since(*self.pose_at.get_or_insert(now));
        if elapsed > Duration::from_millis(900) && !gesture_pose::applied() {
            ui::notify(
                m,
                "The pose didn't start on both characters. Try again.",
                3000,
            );
            return None;
        }
        let native_walk = if kiss {
            false
        } else {
            let movement = if pair.asker {
                peer.flags
            } else {
                world::move_flags(m, p.me)
            };
            movement & (flags::WALKING | flags::RUNNING | flags::SPRINTING) != 0
        };
        if self
            .motion
            .as_mut()?
            .show(
                m,
                p.me,
                p.ped,
                pair.kind,
                pair.asker,
                elapsed.as_secs_f32(),
                native_walk,
            )
            .is_some()
        {
            self.unfitted = None;
        } else if now.saturating_duration_since(*self.unfitted.get_or_insert(now))
            > Duration::from_millis(420)
        {
            ui::notify(
                m,
                "Could not line up the pose. Try again on level ground.",
                2800,
            );
            return None;
        }
        Some(())
    }

    fn step(&mut self, m: &Mod, c: &Client, v: &View, now: Instant) -> Option<()> {
        if v.id.is_none()
            || v.mod_bits & larp_net::world::GESTURES == 0
            || v.players.is_empty()
            || (crate::game_input::blocked() && !crate::resources::gesture_input())
            || crate::menu::is_open()
            || crate::console::is_open()
            || crate::tp::busy()
            || crate::race::current_lock().is_some()
            || !crate::story::free(m)
            || crate::combat::dead()
        {
            return None;
        }
        if self.pair.is_none()
            && (self.next_ask.is_some_and(|t| now < t)
                || self
                    .switch_at
                    .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(500)))
        {
            return Some(());
        }
        let me = game::player_ped(m)?;
        let here = game::coords(m, me)?;
        let bound = self
            .pair
            .map(|p| p.partner)
            .or(self.menu.as_ref().map(|m| m.partner));
        let candidate = match bound {
            Some(p) => nearby(m, v, me, here, p.id, self.pair).filter(|(who, _)| *who == p),
            None => v
                .players
                .keys()
                .filter_map(|&id| nearby(m, v, me, here, id, None))
                .min_by(|(_, a), (_, b)| here.distance(*a).total_cmp(&here.distance(*b))),
        };
        let Some((p, there)) = candidate else {
            if let Some(pair) = self
                .pair
                .filter(|p| p.kind == Gesture::HoldHands && p.phase == Phase::Playing)
            {
                let gap = v.states.get(&pair.partner.id).map(|(s, _)| {
                    ((here.x - s.pos[0]).hypot(here.y - s.pos[1]) * 100.).round() as i32
                });
                m.log(&format!(
                    "gestures: hand hold lost partner, distance cm {gap:?}"
                ));
            }
            if self.pair.is_some() && self.pose_at.is_none() {
                ui::notify(m, "Stay close together on foot to interact.", 2300);
            }
            return None;
        };
        if !world::screen_faded_in(m)
            || !world::can_take_task(m, me)
            || world::in_melee_action(m, me)
            || world::shooting(m, me)
        {
            if self.pair.is_some() && self.pose_at.is_none() {
                ui::notify(
                    m,
                    "Your character is busy. Try again when standing still.",
                    2300,
                );
            }
            return None;
        }
        if let Some(pair) = self.pair {
            let age = now.saturating_duration_since(pair.since);
            if pair.phase != Phase::Playing && age >= GESTURE_WAIT {
                return None;
            }
            if pair.phase != Phase::Incoming {
                let cancel = match (pair.phase.active(), pair.kind) {
                    (true, Gesture::HoldHands) => "Let go",
                    (true, Gesture::Kiss) => "Stop kiss",
                    _ => "Cancel request",
                };
                if cancelled(m) || self.cancel.is_some_and(|h| prompt::pressed(m, h)) {
                    if pair.kind == Gesture::HoldHands {
                        m.log("gestures: hand hold cancelled by local input");
                    }
                    return None;
                }
                if self.cancel.is_none() && !self.cancel_failed {
                    // The title can bind menu back to Shift, which also
                    // changes pace on foot. Keep Backspace and pad B too.
                    let control = if pair.kind == Gesture::HoldHands && pair.phase.active() {
                        prompt::USE
                    } else {
                        list_menu::MENU_CANCEL
                    };
                    self.cancel = prompt::create(m, cancel, control);
                    if self.cancel.is_none() {
                        self.cancel_failed = true;
                        ui::notify(m, "Press Backspace or B to stop.", 2300);
                    }
                }
                if pair.phase.active() {
                    return self.play(m, c, pair, v, [here, there], now);
                }
                return Some(());
            }
        }
        self.choose(m, c, p, there, here, now);
        Some(())
    }
}

pub(crate) fn tick(m: &Mod, c: &Client, v: &View, events: &[Event]) {
    if v.mod_bits & larp_net::world::GESTURES == 0 {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.pair.is_some() || state.menu.is_some() || state.prompt.is_some() {
            state.finish(m, None);
        }
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    for e in events {
        match e {
            Event::Gesture { .. } => state.receive(m, c, v, e, now),
            Event::Left(id) | Event::Respawned(id) | Event::Died { id, .. }
                if v.id == Some(*id) || state.pair.is_some_and(|p| p.partner.id == *id) =>
            {
                state.finish(m, Some(c))
            }
            _ => {}
        }
    }
    if drops_offer(crate::gesture_asks::on(), state.pair) {
        // Asks were switched off with a prompt up: decline it like a Decline.
        state.finish(m, Some(c));
    }
    if state.step(m, c, v, now).is_none() {
        if state.pair.is_some() {
            state.finish(m, Some(c))
        } else {
            state.dismiss(m)
        }
    }
}

pub(crate) fn clear(m: &Mod) {
    let mut state = std::mem::take(&mut *STATE.lock().unwrap_or_else(|e| e.into_inner()));
    state.finish(m, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gesture_scroll_only_moves_the_highlight() {
        let mut menu = Menu {
            partner: Partner {
                id: 7,
                me: Guid::default(),
                ped: Guid::default(),
            },
            rows: choices(None),
            generation: 1,
            selected: 0,
            opened: Instant::now(),
            released: false,
        };
        assert_eq!(menu.rows[0].0, "Kiss");
        assert_eq!(menu.rows[1].0, "Hold hands");
        assert_eq!(menu.input(-1, true, false), None);
        assert_eq!(
            menu.input(0, true, false),
            Some(GestureAction::Invite(Gesture::HoldHands))
        );
        assert_eq!(menu.input(1, false, false), None);
        assert_eq!(
            menu.input(0, true, false),
            Some(GestureAction::Invite(Gesture::Kiss))
        );
        assert_eq!(menu.input(-1, true, true), Some(GestureAction::Stop));
        for kind in [Gesture::Kiss, Gesture::HoldHands] {
            menu.rows = choices(Some(kind));
            menu.selected = 0;
            assert_eq!(menu.input(0, true, false), Some(GestureAction::Accept));
            assert_eq!(menu.input(1, false, false), None);
            assert_eq!(menu.input(0, true, false), Some(GestureAction::Stop));
        }
    }

    #[test]
    fn gesture_follower_on_the_inside_of_a_tight_turn_does_not_run_past_the_leader() {
        let leader = PlayerState {
            velocity: [0., 1.5, 0.],
            ..PlayerState::default()
        };
        let here = Vector3::new(WALKING_GAP, 0., 0.);
        // The leader is walking around the follower. Their partner's
        // spot is almost stationary and can even move slightly backwards.
        for turn in [-1.5 / WALKING_GAP, -3.] {
            let to = goal(Gesture::HoldHands, here, &leader, 0., 1., turn).unwrap();
            assert!(to.at.distance(to.slot) < 0.01);
        }
        let to = goal(Gesture::HoldHands, here, &leader, 0., 1., -1.9).unwrap();
        assert!(to.at.y > 0.24 && to.at.y < 0.65);
        let outside = goal(Gesture::HoldHands, here, &leader, 0., 1., 1.9).unwrap();
        assert!((outside.at.y - 2.4).abs() < 0.01);
    }

    #[test]
    fn gesture_walk_uses_the_moving_gap_for_both_position_and_corner_speed() {
        for heading in [0_f32, 90., 180., 270.] {
            let (s, c) = heading.to_radians().sin_cos();
            let leader = PlayerState {
                velocity: [-s * 1.55, c * 1.55, 0.],
                heading,
                ..PlayerState::default()
            };
            let here = Vector3::new(c * 0.62, s * 0.62, 0.);
            for turn in [-1., 0., 1.] {
                let to = goal(Gesture::HoldHands, here, &leader, 0., 1., turn).unwrap();
                assert!(to.slot.distance(here) < 0.01);
                assert!((to.speed() - (1.55 + turn * 0.62)).abs() < 0.01);
            }
        }
    }

    #[test]
    fn gesture_kiss_steps_in_without_making_a_close_pair_back_away() {
        let partner = PlayerState::default();
        let step = |gap: f32| {
            goal(
                Gesture::Kiss,
                Vector3::new(0., -gap, 0.),
                &partner,
                0.,
                0.,
                0.,
            )
        };
        assert!(step(0.39).is_none());
        assert!(kiss_in_reach(0.39, 0.48, 0.25));
        assert!((step(0.70).unwrap().at.y + 0.40).abs() < 0.01);
    }

    #[test]
    fn gesture_closes_a_visible_gap_even_without_leader_velocity() {
        let leader = PlayerState::default();
        let here = Vector3::new(0.68, -0.15, 0.);
        let follow = goal(Gesture::HoldHands, here, &leader, 0.04, 1., 0.).unwrap();
        assert!(follow.at.y > here.y);
    }

    #[test]
    fn gesture_walk_follows_even_when_the_game_ignores_the_order() {
        for fps in [30., 60., 120.] {
            let dt = 1. / fps;
            let mut here = Vector3::new(0.68, 0., 1.);
            let mut leader = PlayerState::default();
            leader.velocity = [0., 1.45, 0.];
            leader.pos[2] = 1.1;
            for _ in 0..(2. * fps) as usize {
                leader.pos[1] += 1.45 * dt;
                if let Some(to) = goal(Gesture::HoldHands, here, &leader, 0., 1., 0.)
                    && let Some(next) = catch_up(here, here, to, dt)
                {
                    assert!(next.distance(here) <= 0.0651);
                    assert_eq!(next.z, 1.);
                    here = next;
                }
            }
            assert!((here.y - 2.9).abs() < 0.08);
        }
    }

    #[test]
    fn gesture_turn_prediction_handles_wrap_and_stale_samples() {
        let mut last = PlayerState {
            heading: 358.,
            time: 100,
            ..PlayerState::default()
        };
        let leader = PlayerState {
            heading: 2.,
            time: 150,
            ..PlayerState::default()
        };
        assert!((turn_rate(&leader, Some(&last)) - 80_f32.to_radians()).abs() < 0.001);
        assert_eq!(turn_rate(&leader, None), 0.);
        last.time = 150;
        assert_eq!(turn_rate(&leader, Some(&last)), 0.);
        last.time = u32::MAX - 200;
        assert_eq!(turn_rate(&leader, Some(&last)), 0.);
    }

    #[test]
    fn gesture_walk_keeps_up_at_20_fps() {
        let mut here = Vector3::new(0.68, 0., 0.);
        let mut leader = PlayerState::default();
        leader.velocity = [0., 1.6, 0.];
        for frame in 1..=160 {
            leader.pos[1] = frame as f32 * 0.08;
            let target = goal(Gesture::HoldHands, here, &leader, 0., 1., 0.).unwrap();
            let next = catch_up(here, here, target, 0.05).unwrap();
            assert!(next.distance(here) <= 0.14);
            assert!((next.y - leader.pos[1]).abs() < 0.1);
            here = next;
        }
    }

    #[test]
    fn gesture_accepts_a_nearby_peer_when_the_visible_copy_lags() {
        for (shown, sent) in [(0.51, 0.72), (0.72, 0.51), (0.61, 0.61)] {
            assert!(kiss_in_reach(shown, sent, 0.8));
        }
        assert!(!kiss_in_reach(0.9, 0.88, 1.3));
        assert!(!kiss_in_reach(1.3, 0.51, 1.3));
        assert!(!kiss_in_reach(0.51, 1.3, 1.3));
        assert!(!kiss_in_reach(f32::NAN, 0.51, 1.3));
        assert!(!kiss_in_reach(0.28, 0.28, 0.1));
    }

    #[test]
    fn gesture_follow_never_uses_forward_pace_to_pull_a_walker_backwards() {
        let leader = PlayerState {
            velocity: [0., 1.5, 0.],
            ..PlayerState::default()
        };
        let here = Vector3::new(0.68, 0.18, 0.);
        let to = goal(Gesture::HoldHands, here, &leader, 0., 1., 0.).unwrap();
        assert!(catch_up(here, here, to, 1. / 60.).is_none());
        let here = Vector3::new(WALKING_GAP + 0.19, 0., 0.);
        let to = goal(Gesture::HoldHands, here, &leader, 0., 1., 0.).unwrap();
        let step = catch_up(here, here, to, 1. / 60.).unwrap();
        assert!(here.x - step.x < 0.017);
    }

    #[test]
    fn gesture_follower_keeps_the_walk_order_across_normal_updates() {
        let now = Instant::now();
        let here = Vector3::new(0.68, 0., 0.);
        let mut leader = PlayerState::default();
        leader.velocity = [0., 1.45, 0.];
        let to = goal(Gesture::HoldHands, here, &leader, 0., 2., 0.).unwrap();
        assert!(to.at.y > 1.8);
        let step = Step {
            me: Guid::default(),
            to,
            sent: now,
        };
        leader.pos[1] = 0.58;
        let next = goal(
            Gesture::HoldHands,
            Vector3::new(0.68, 0.58, 0.),
            &leader,
            0.,
            2.4,
            0.,
        )
        .unwrap();
        let later = now + Duration::from_millis(400);
        assert!(!step.refresh(next, later, || Some(1)));
        assert!(!step.refresh(next, later, || None));
        assert!(step.refresh(next, later, || Some(3)));
        assert!(step.refresh(next, now + Duration::from_millis(1200), || None));
    }

    #[test]
    fn gesture_kiss_makes_room_when_already_too_close() {
        let peer = PlayerState::default();
        let mut here = Vector3::new(0., -0.25, 0.1);
        for frame in 1..=60 {
            let Some(to) = goal(Gesture::Kiss, here, &peer, 0., frame as f32 / 60., 0.) else {
                break;
            };
            let next = catch_up(here, here, to, 1. / 60.).unwrap();
            assert!(next.y < here.y && next.z == here.z);
            here = next;
        }
        assert!(KISS_GAP.contains(&-here.y));
    }

    #[test]
    fn gesture_follower_steps_around_the_leader_on_a_reversal() {
        let mut here = Vector3::new(0.68, 0., 0.);
        let leader = PlayerState {
            heading: 180.,
            ..PlayerState::default()
        };
        for _ in 0..180 {
            let Some(to) = goal(Gesture::HoldHands, here, &leader, 0., 2., 0.) else {
                break;
            };
            if let Some(next) = catch_up(here, here, to, 1. / 60.) {
                assert!(next.x.hypot(next.y) > 0.48);
                here = next;
            }
        }
        assert!((here.x + 0.68).hypot(here.y) < 0.06);
    }

    #[test]
    fn gesture_walk_does_not_double_a_step_or_snap_after_a_stall() {
        let here = Vector3::new(0.68, -0.10, 0.);
        let to = goal(
            Gesture::HoldHands,
            here,
            &PlayerState::default(),
            0.,
            1.,
            0.,
        )
        .unwrap();
        assert!(catch_up(Vector3::new(0.68, -0.13, 0.), here, to, 0.016).is_none());
        assert!(catch_up(here, here, to, 0.3).is_none());
        assert!(catch_up(here, here, to, f32::NAN).is_none());
    }

    #[test]
    fn gesture_follows_on_the_right_through_a_turn_and_stops() {
        let here = Vector3::new(0.68, 0., 0.);
        let mut lead = PlayerState::default();
        let follow = |s: &PlayerState| goal(Gesture::HoldHands, here, s, 0.05, 2., 0.);
        assert!(follow(&lead).is_none());
        lead.velocity = [0., 1.4, 0.];
        let to = follow(&lead).unwrap();
        assert!((to.at.x - WALKING_GAP).abs() < 0.001);
        // Keep the side position close and the walking task far enough
        // ahead that it doesn't brake at every network update.
        assert!((to.slot.y - 0.07).abs() < 0.001);
        assert!((to.at.y - to.slot.y - 2.4).abs() < 0.001);
        let now = Instant::now();
        let step = Step {
            me: Guid::default(),
            to,
            sent: now,
        };
        lead.heading = 90.;
        lead.velocity = [-1.4, 0., 0.];
        let next = follow(&lead).unwrap();
        assert!(next.at.x < here.x && next.at.y > 0.);
        assert!(next.slot.x > 0. && next.slot.y > 0.);
        assert!(
            !step.refresh(next, now + Duration::from_millis(30), || panic!(
                "too early to query"
            ))
        );
        assert!(step.refresh(next, now + Duration::from_millis(150), || None));
        assert!(goal(Gesture::HoldHands, here, &lead, 0.6, 2., 0.).is_none());
        lead.pos[0] = -2.;
        assert!(follow(&lead).is_none());
        lead.pos[0] = f32::NAN;
        assert!(follow(&lead).is_none());
    }

    #[test]
    fn gesture_waits_for_the_turn_before_accepting_a_pose() {
        assert!(facing_partner(Gesture::Kiss, true, [0., 0.5], 355.));
        assert!(!facing_partner(Gesture::Kiss, false, [0., 0.5], 180.));
        assert!(facing_partner(Gesture::HoldHands, true, [0.68, 0.], 0.));
        assert!(facing_partner(Gesture::HoldHands, false, [-0.68, 0.], 0.));
        assert!(!facing_partner(Gesture::HoldHands, true, [-0.68, 0.], 0.));
        assert!(!facing_partner(Gesture::HoldHands, false, [0.68, 0.], 0.));
        assert!(!facing_partner(Gesture::Kiss, true, [0., 0.], 0.));
        assert!(!facing_partner(Gesture::Kiss, true, [0., 0.5], f32::NAN));
    }

    #[test]
    fn gesture_kiss_steps_into_reach_once() {
        let here = Vector3::new(0., -1.35, 0.);
        let peer = PlayerState::default();
        let step = goal(Gesture::Kiss, here, &peer, 0.05, 0.2, 0.).unwrap();
        assert!((step.at.y + KISS_TARGET).abs() < 0.001);
        assert_eq!(step.heading, 0.);
        assert!(goal(Gesture::Kiss, step.at, &peer, 0.05, 0.8, 0.).is_none());
        assert!(goal(Gesture::Kiss, here, &peer, 0.05, 1.6, 0.).is_none());
    }

    #[test]
    fn gesture_prepares_once_and_waits_for_the_partner_before_playback() {
        let now = Instant::now();
        for kind in [Gesture::Kiss, Gesture::HoldHands] {
            for asker in [true, false] {
                let mut pair = Pair {
                    partner: Partner {
                        id: 7,
                        me: Guid::default(),
                        ped: Guid::default(),
                    },
                    kind,
                    token: 5,
                    since: now,
                    phase: if asker { Phase::Asked } else { Phase::Accepted },
                    asker,
                };
                assert!(!pair.ready());
                assert!(!pair.prepare(7, 6, kind, now));
                assert!(pair.prepare(7, 5, kind, now));
                assert_eq!(pair.phase, Phase::Preparing);
                assert!(!pair.start(7, 5, kind, now));
                assert!(!pair.prepare(7, 5, kind, now));
                assert!(pair.ready());
                assert!(!pair.ready());
                assert_eq!(pair.phase, Phase::Ready);
                let later = now + Duration::from_secs(2);
                assert!(!pair.start(7, 4, kind, later));
                assert!(!pair.start(8, 5, kind, later));
                assert!(pair.start(7, 5, kind, later));
                assert_eq!(pair.phase, Phase::Playing);
                assert_eq!(pair.since, now, "do not turn side by side a second time");
                assert!(!pair.start(7, 5, kind, later));
            }
        }
    }

    #[test]
    fn gesture_switching_asks_off_drops_only_a_pending_incoming_offer() {
        let partner = Partner {
            id: 7,
            me: Guid::default(),
            ped: Guid::default(),
        };
        let pair = |phase, asker| {
            Some(Pair {
                partner,
                kind: Gesture::Kiss,
                token: 1,
                since: Instant::now(),
                phase,
                asker,
            })
        };
        // Switched off after the prompt appeared: declined.
        assert!(drops_offer(false, pair(Phase::Incoming, false)));
        // Still on: the prompt stays.
        assert!(!drops_offer(true, pair(Phase::Incoming, false)));
        // Our own outgoing ask survives.
        assert!(!drops_offer(false, pair(Phase::Asked, true)));
        // Accepted and active gestures survive.
        for phase in [
            Phase::Accepted,
            Phase::Preparing,
            Phase::Ready,
            Phase::Playing,
        ] {
            assert!(!drops_offer(false, pair(phase, false)));
            assert!(!drops_offer(false, pair(phase, true)));
        }
        assert!(!drops_offer(false, None));
    }

    #[test]
    fn gesture_needs_local_consent_for_this_offer() {
        let now = Instant::now();
        let mut pair = Pair {
            partner: Partner {
                id: 7,
                me: Guid::default(),
                ped: Guid::default(),
            },
            kind: Gesture::Kiss,
            token: 5,
            since: now,
            phase: Phase::Incoming,
            asker: false,
        };
        assert!(!pair.start(7, 5, Gesture::Kiss, now));
        assert!(!can_receive(Some(pair), pair.partner, 6));
        let sent = Pair {
            phase: Phase::Asked,
            token: next_token(7),
            ..pair
        };
        let other = next_token(3);
        assert_ne!(other >> 32, sent.token >> 32);
        assert!(can_receive(Some(sent), pair.partner, other));
        assert!(!can_receive(
            Some(sent),
            Partner {
                id: 8,
                ..pair.partner
            },
            other
        ));
        pair.phase = Phase::Accepted;
        assert!(!pair.start(8, 5, Gesture::Kiss, now));
        assert!(!pair.start(7, 4, Gesture::Kiss, now));
        assert!(!pair.start(7, 5, Gesture::HoldHands, now));
        assert!(!pair.start(7, 5, Gesture::Kiss, now + GESTURE_WAIT));
        assert!(pair.start(7, 5, Gesture::Kiss, now));
        assert!(!pair.start(7, 5, Gesture::Kiss, now));
    }
    #[test]
    fn gesture_walk_keeps_consent_across_a_kerb_or_a_pace_change() {
        for flag in [
            flags::IN_AIR,
            flags::SPRINTING,
            flags::SPRINTING | flags::RUNNING,
        ] {
            assert!(compatible_motion(flag, true));
            assert!(!compatible_motion(flag, false));
        }
        for flag in [
            flags::JUMPING,
            flags::CLIMBING,
            flags::RAGDOLL,
            flags::DEAD,
            flags::SHOOTING,
        ] {
            assert!(!compatible_motion(flag | flags::IN_AIR, true));
        }
        assert!(compatible_motion(flags::WALKING, false));
        assert!(compatible_motion(flags::RUNNING, true));
    }

    #[test]
    fn gesture_requires_both_characters_out_of_the_car() {
        let foot = PlayerState::default();
        let outside = Some(false);
        assert!(both_on_foot(&foot, outside, outside));
        for seated in [None, Some(true)] {
            assert!(!both_on_foot(&foot, seated, outside));
            assert!(!both_on_foot(&foot, outside, seated));
        }
        let mut peer = foot;
        for seat in [-1, 0, 1, 2] {
            peer.seat = seat;
            assert!(!both_on_foot(&peer, outside, outside));
        }
        peer.seat = larp_net::proto::NO_SEAT;
        peer.seat_parent = 12;
        assert!(!both_on_foot(&peer, outside, outside));
        peer.seat_parent = 0;
        for flag in [flags::DRIVER, flags::IN_VEHICLE] {
            peer.flags = flag;
            assert!(!both_on_foot(&peer, outside, outside));
        }
        peer.flags = 0;
        peer.vehicle = 9;
        assert!(!both_on_foot(&peer, outside, outside));
    }

    #[test]
    fn gesture_range_leaves_room_to_step_into_place() {
        let a = Vector3::new(0., 0., 0.);
        let b = Vector3::new(1., 0., 0.);
        assert!(can_reach(a, b));
        assert!(can_reach(a, Vector3::new(1.35, 0., 0.)));
        assert!(!can_reach(a, Vector3::new(2.1, 0., 0.)));
        assert!(!can_reach(a, Vector3::new(f32::NAN, 0., 0.)));
        assert!(!can_reach(a, Vector3::new(0.6, 0., 0.8)));
        assert!(can_reach(a, Vector3::new(0.6, 0., 0.)));
    }
}
