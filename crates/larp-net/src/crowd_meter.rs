//! Run this ignored test alone with --ignored --nocapture --test-threads=1.
//! Production clients, feed, outboxes and Quinn; no game or external socket.
use crate::{
    Client, Identity, ObjectKind, PlayerState, flags,
    proto::{self, Datagram},
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static CENTRE: AtomicU32 = AtomicU32::new(0);
static ON: AtomicBool = AtomicBool::new(false);
static LOG: Mutex<Vec<Sample>> = Mutex::new(Vec::new());
struct Sample {
    at: Instant,
    receiver: Option<u32>,
    kind: &'static str,
    from: u32,
    ms: u32,
    bytes: usize,
}

// None = server handing to Quinn. Some = read by the receiving client.
// No packet contents retained. Stream and echo traffic is in UDP totals only.
pub(crate) fn note(receiver: Option<u32>, b: &[u8]) {
    if !ON.load(Ordering::Acquire) || receiver.is_some_and(|id| id != CENTRE.load(Ordering::Relaxed)) {
        return;
    }
    let at = Instant::now();
    let (kind, from, ms) = if let Some((id, _, body)) = proto::decode_pose(b) {
        let Some(stamp) = stamp(body) else { return };
        ("pose", id, stamp)
    } else if b.first() == Some(&crate::compact_pose::TAG) {
        let Some(header) = b.get(21..23) else { return };
        let mask = usize::from(u16::from_le_bytes([header[0],header[1]])).div_ceil(8);
        let Some(bits) = b.get(27+mask..32+mask) else {return};
        let ms = u32::from_le_bytes(bits[..4].try_into().unwrap());
        if tag(ms) >> 32 != u64::from(bits[4]) { return }
        ("pose", u32::from_le_bytes(b[1..5].try_into().unwrap()), ms)
    } else if let Some((id, ms, _, _)) = proto::decode_voice_heard(b) {
        ("voice", id, ms)
    } else {
        match Datagram::decode(crate::compact_state::unpack(b).as_deref().unwrap_or(b)) {
            Some(Datagram::State { from, state }) => ("state", from, state.time),
            Some(Datagram::Object { id, state }) => ("object", id, state.time),
            _ => return,
        }
    };
    LOG.lock().unwrap().push(Sample { at, receiver, kind, from, ms, bytes: b.len() });
}

fn tag(ms: u32) -> u64 {
    let check = ms.to_le_bytes().into_iter().fold(0u8, |a, b| a.rotate_left(1) ^ b);
    u64::from(ms) | (u64::from(check ^ 0xd1) << 32)
}
fn stamp(b: &[u8]) -> Option<u32> {
    if !b.starts_with(b"SXR2") {
        return None;
    }
    let start = 18 + usize::from(u16::from_le_bytes(b.get(12..14)?.try_into().ok()?)).div_ceil(8);
    let slots = b.get(start..start + 240)?;
    let bits = slots.chunks_exact(6).enumerate().fold(0u64, |v, (i, s)| v | (u64::from(s[5] >> 7) << i));
    (bits == tag(bits as u32)).then_some(bits as u32)
}

// pose.rs::encode: 80 of 560 joints, six-byte smallest-three (w biggest),
// translations, playback stamp and optional clip. Synthetic, not a game rig.
pub(crate) fn pose(ms: u32, fight: bool, car: bool) -> Vec<u8> {
    fixture_pose(ms, fight, car, false, 80)
}
fn fixture_pose(ms: u32, fight: bool, car: bool, idle: bool, joints: usize) -> Vec<u8> {
    let mut b = b"SXR2".to_vec();
    b.extend(42u64.to_le_bytes());
    b.extend(560u16.to_le_bytes());
    b.extend(123u32.to_le_bytes());
    b.resize(88, 0);
    let bits = tag(ms);
    for i in 0..joints {
        b[18 + i * 7 / 8] |= 1 << (i * 7 % 8);
        let phase = (if idle { 0 } else { ms }) as f32 * if fight { 0.016 } else { 0.006 } + i as f32;
        let x = (16383. + if car { 300. } else { 9000. } * phase.sin()).round() as u64;
        let mut q = 3 | (x << 2) | (16383u64 << 17) | (16383u64 << 32);
        if i < 40 {
            q |= ((bits >> i) & 1) << 47;
        }
        b.extend_from_slice(&q.to_le_bytes()[..6]);
    }
    let count = if fight { 6u8 } else { 2 };
    b.push(count);
    for i in 0..count {
        b.extend((u16::from(i) * 7).to_le_bytes());
        b.extend([0, 0, 0, 0, 20, 0]);
    }
    if fight {
        b.extend(1u64.to_le_bytes());
        b.extend(((ms % 900) as f32 / 1000.).to_le_bytes());
        b.extend(0.9f32.to_le_bytes());
        b.extend([1, 0x5c, 0x1c]);
    }
    b
}
#[test]
fn meter_fixture() {
    let npc = fixture_pose(23, false, false, false, 49);
    assert_eq!(npc.len(), 399);
    assert_eq!(stamp(&npc), Some(23));
    for (fight, len) in [(true, 636), (false, 585)] {
        let p = pose(0x87654321, fight, false);
        assert_eq!(p.len(), len);
        assert_eq!(p[18..88].iter().map(|b| b.count_ones()).sum::<u32>(), 80);
        assert_eq!(stamp(&p), Some(0x87654321));
        assert_eq!(proto::decode_pose(&proto::encode_pose(2, 3, &p)).unwrap().2, p);
    }
}

fn udp(s: &super::Server) -> (u64, u64, [u64; crate::outbox::LANES]) {
    super::hub(&s.hub)
        .peers
        .values()
        .map(|p| {
            let a = p.conn.stats();
            (a.udp_tx.bytes, a.path.lost_packets, p.out.snapshot())
        })
        .fold((0, 0, [0; crate::outbox::LANES]), |(a, b, c), (x, y, z)| (a + x, b + y, std::array::from_fn(|i| c[i] + z[i])))
}
fn wait(mut ok: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(15);
    while !ok() {
        assert!(Instant::now() < until, "crowd did not settle");
        thread::sleep(Duration::from_millis(20));
    }
}
const WARM: u32 = 2000;
// Repeat a deterministic synthetic second, pre-encoded outside the timed path.
// Mirror voice.rs: mono 16 kHz, 20 ms, 24 kbps VoIP and downsampled legacy prefix.
fn speech() -> Vec<Vec<u8>> {
    use opus_pure::{Application, OpusEncoder};
    let mut codec = OpusEncoder::new(16000, 1, Application::Voip).unwrap();
    codec.bitrate_bps = 24_000;
    (0..50).map(|j| {
        let pcm: [f32; 320] = std::array::from_fn(|i| {
            let t = (320 * j + i) as f32 * std::f32::consts::TAU / 16000.;
            let a = 172. * t + 4. * (3. * t).sin();
            (0.3 + 0.1 * (7. * t).sin()) * (a.sin() + 0.45 * (3. * a).sin() + 0.2 * (8. * a).sin())
        });
        let mut b = vec![proto::LEGACY_VOICE_MARKER];
        b.extend(pcm.chunks_exact(2).map(|v| {
            let x = (v[0] + v[1]) * 0.5;
            (128.0 + 127.0 * x.signum() * (255.0 * x.abs()).ln_1p() / 256.0_f32.ln()).round() as u8
        }));
        let mut packet = [0; proto::MAX_OPUS_VOICE];
        let len = codec.encode(&pcm, pcm.len(), &mut packet).unwrap();
        b.push(proto::OPUS_VOICE_MARKER);
        b.extend_from_slice(&packet[..len]);
        assert!(proto::voice_extension(&b).is_some());
        b
    }).collect()
}

fn run(n: usize, seconds: u32, spread: bool, talkers: usize, frames: &[Vec<u8>]) {
    println!("case n={n} spread={spread} talkers={talkers}");
    // METER_SPREAD_M: how far apart the six groups stand when spread (180 m).
    let apart = std::env::var("METER_SPREAD_M").ok().map_or(180., |s| s.parse::<f32>().unwrap());
    let offset = |i: usize| if spread { apart * (i % 6) as f32 } else { 0. };
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let mut server = rt
        .block_on(super::start(
            super::ServerOptions { bind: ([127, 0, 0, 1], 0).into(), max_players: 64, ..Default::default() },
            |_| {},
        ))
        .unwrap();
    // METER_DUAL_VOICE: games from before compact voice, sent each frame whole.
    let connect = if std::env::var_os("METER_DUAL_VOICE").is_some() { Client::connect_without_compact_voice } else { Client::connect };
    let clients: Vec<_> = (0..n)
        .map(|i| connect(&server.addr.to_string(), &format!("meter{i}"), Identity::generate().unwrap()).unwrap())
        .collect();
    wait(|| {
        clients.iter().all(|c| {
            let v = c.view();
            v.id.is_some() && v.players.len() == n - 1
        })
    });
    let ids: Vec<_> = clients.iter().map(|c| c.view().id.unwrap()).collect();
    server.handle().set_voice_policy(super::VoicePolicy::new(8., 30., 60.));
    for (i, c) in clients.iter().enumerate() {
        c.emit("sixm:voice:wideband", Vec::new());
        let pos = [offset(i), 0., 0.];
        match i % 5 {
            4 => c.spawn_object(ObjectKind::Vehicle, 99, pos, 0.),
            2 => c.spawn_object(ObjectKind::Ped, 42, pos, 0.),
            _ => {}
        }
    }
    wait(|| server.objects().len() == 2 * (n / 5) && super::hub(&server.hub).peers.values().all(|p| p.voice_wideband));
    let peds: HashMap<_, _> = server.objects().into_iter().filter(|o| o.kind == ObjectKind::Ped).map(|o| (o.owner, o.id)).collect();
    assert_eq!(peds.len(), n / 5);
    let cars: HashMap<_, _> = server.objects().into_iter().filter(|o| o.kind == ObjectKind::Vehicle).map(|o| (o.owner, o.id)).collect();
    assert_eq!(cars.len(), n / 5);
    let mut due = vec![[0u32; 6]; n];
    for (i, d) in due.iter_mut().enumerate() {
        d.fill((i * 41 / n) as u32);
    }
    let mut offered = BTreeMap::new();
    let mut before = None;
    let (mut last_ms, mut worst_ms, mut late) = (0u32, 0u32, 0u32);
    let end = WARM + seconds * 1000;
    LOG.lock().unwrap().clear();
    let mut melee_bytes = 0;
    let origin = Instant::now();
    CENTRE.store(ids[0], Ordering::Relaxed);
    ON.store(true, Ordering::Release);
    loop {
        let ms = origin.elapsed().as_millis() as u32;
        if ms >= end {
            break;
        }
        if ms >= WARM {
            worst_ms = worst_ms.max(ms - last_ms);
            late += u32::from(ms - last_ms >= 20);
        }
        last_ms = ms;
        if ms >= WARM && before.is_none() {
            before = Some(udp(&server));
        }
        for (i, c) in clients.iter().enumerate() {
            let d = &mut due[i];
            let car = cars.get(&ids[i]);
            let fight = i % 5 == 1;
            let mut send = |slot: usize, period: u32, kind: &'static str| {
                if ms < d[slot] {
                    return false;
                }
                d[slot] += period;
                if d[slot] <= ms {
                    d[slot] = ms + period
                }
                if ms >= WARM {
                    *offered.entry(kind).or_insert(0usize) += n - 1;
                }
                true
            };
            if send(0, 50, "state") {
                let r = if i == 0 { 0. } else { 2. + (i * 13 % 12) as f32 };
                let idle = matches!(i % 5, 0 | 3);
                let w = if idle { 0. } else if car.is_some() { 0.25 } else { 0.073 };
                let a = i as f32 * 2.4 + ms as f32 * w / 1000.;
                let (sin, cos) = a.sin_cos();
                let v = r * w;
                let mut s = PlayerState {
                    seq: ms + 1,
                    time: ms,
                    model: 42,
                    health: 200,
                    heading: a.to_degrees().rem_euclid(360.),
                    speed: v,
                    velocity: [-sin * v, cos * v, 0.],
                    pos: [offset(i) + cos * r, sin * r, 0.],
                    flags: if idle { 0 } else { flags::RUNNING },
                    seat: crate::NO_SEAT,
                    ..Default::default()
                };
                if let Some(&oid) = car {
                    s.vehicle = 99;
                    s.seat_parent = oid;
                    s.seat = -1;
                    s.flags = flags::IN_VEHICLE | flags::DRIVER;
                    s.driver_inputs =
                        Some(crate::DriverInputs { steer: 0.2, throttle: 0.45, ..Default::default() });
                    s.lights = Some(Default::default());
                    c.send_object_state(oid, s);
                }
                if let Some(&oid) = peds.get(&ids[i]) && send(5, 100, "npc_state") {
                    c.send_object_state(oid, s);
                }
                c.send_state(s);
            }
            // 49 rotations, 2 placements: 399 B under pose.rs's 400 B NPC budget.
            if let Some(&oid) = peds.get(&ids[i]) && send(4, 100, "npc_pose") {
                c.send_object_pose(oid, ms + 1, fixture_pose(ms, false, false, false, 49));
            }
            if send(1, 45, "pose") {
                c.send_pose(ms + 1, fixture_pose(ms, fight, car.is_some(), matches!(i % 5, 0 | 3), 80));
            }
            if i < talkers && send(2, 20, "voice") {
                let frame = frames[(ms as usize / 20 + i) % frames.len()].clone();
                c.send_voice(ms, frame);
            }
            if fight && send(3, 900, "melee") {
                if ms >= WARM {
                    let msg = proto::ServerMsg::Melee { from: ids[i], target: None };
                    melee_bytes += (4 + serde_json::to_vec(&msg).unwrap().len()) * (n - 1);
                    c.ping(ids[0]);
                }
                c.melee(None);
            }
        }
        thread::sleep(Duration::from_millis(1));
    }
    let after = udp(&server);
    println!("scheduler worst_ms={worst_ms} gaps_ge20ms={late} measured_end_ms={}", origin.elapsed().as_millis());
    // Drain delayed datagrams, but select only original sends inside the window.
    thread::sleep(Duration::from_millis(500));
    ON.store(false, Ordering::Relaxed);
    let mut log = std::mem::take(&mut *LOG.lock().unwrap());
    assert_eq!(server.players().len(), n);
    let before = before.unwrap();
    // Report car and ped states separately by registered id (source-time window).
    let mut object_states = [0usize; 2];
    for e in &log {
        if e.receiver.is_none() && e.kind == "object" && (WARM..end).contains(&e.ms) {
            object_states[usize::from(peds.values().any(|&id| e.from == id))] += e.bytes;
        }
    }
    println!("state_mix car_B={} npc_B={}", object_states[0], object_states[1]);
    let scale = 8e-6 / (seconds as f64 * n as f64);
    let kinds: [u64; crate::outbox::LANES] = std::array::from_fn(|i| after.2[i] - before.2[i]);
    println!("METER n={n} spread={spread} talkers={talkers} seconds={seconds} udp={} lost={} app={kinds:?} Mbps={:.5}",
        after.0 - before.0, after.1 - before.1, (after.0 - before.0) as f64 * scale);
    // Player priority can fill the NPC pose budget before a single ped.
    if n <= 20 || spread { assert!(kinds[3] > 0, "NPC poses missing"); }
    assert_eq!(kinds[4] > 0, talkers > 0);
    println!(
        "visible_n={} total_n={n} UDP_Mbps={:.3} QUIC_lost={} offered_fanout={offered:?}",
        n - 1,
        (after.0 - before.0) as f64 * 8e-6 / seconds as f64,
        after.1 - before.1
    );
    let mut ping: Vec<_> = clients
        .iter()
        .flat_map(Client::events)
        .filter_map(|e| match e {
            crate::Event::Pong { rtt, .. } => Some(rtt.as_secs_f64() * 1000.),
            _ => None,
        })
        .collect();
    ping.sort_by(f64::total_cmp);
    println!(
        "reliable RTT including auto pings: n={} p95_ms={:?}, melee expected framed B/s={:.0}",
        ping.len(),
        ping.get(ping.len() * 95 / 100),
        melee_bytes as f64 / f64::from(seconds)
    );
    log.sort_by_key(|e| e.at);
    report(&log, &ids, &cars, origin, end, seconds as f64);
    drop(clients);
    rt.block_on(server.goodbye());
}

fn report(log: &[Sample], ids: &[u32], cars: &HashMap<u32, u32>, origin: Instant, end: u32, seconds: f64) {
    let n = ids.len();
    for kind in ["state", "pose", "object", "voice"] {
        let rows = log.iter().filter(|e| e.kind == kind && (WARM..end).contains(&e.ms));
        let (mut tx, mut bytes, mut rx, mut one) = (0, 0usize, 0usize, 0usize);
        let mut delay = Vec::new();
        for e in rows {
            if let Some(id) = e.receiver {
                rx += 1;
                if id == ids[0] {
                    one += e.bytes;
                }
                delay.push((e.at - origin).as_secs_f64() * 1000. - f64::from(e.ms));
            } else {
                tx += 1usize;
                bytes += e.bytes;
            }
        }
        delay.sort_by(f64::total_cmp);
        let p = |q: usize| delay.get(delay.len() * q / 100).copied().unwrap_or(f64::NAN);
        let rate = bytes as f64 / seconds;
        println!(
            "{kind}: B/msg={:.1} tx/s={:.1} tx_B/s={rate:.0} mean_B/s={:.0} centre_rx_B/s={:.0} attempted={tx} centre_received={rx} centre_ms_p50/95/99={:.1}/{:.1}/{:.1} over100={}",
            bytes as f64 / tx.max(1) as f64,
            tx as f64 / seconds,
            rate / n as f64,
            one as f64 / seconds,
            p(50),
            p(95),
            p(99),
            delay.iter().filter(|&&x| x > 100.).count()
        );
    }
    // Replay the centre receiver's on-foot lanes against a known source clock.
    let (mut dry, mut empty, mut frames, mut served, mut lanes, mut worst) = (0, 0, 0, 0, 0, 0);
    for &id in ids.iter().skip(1).filter(|id| !cars.contains_key(*id)) {
        lanes += 1;
        let mut events =
            log.iter().filter(|e| e.receiver == Some(ids[0]) && e.from == id && e.kind == "pose").peekable();
        let mut q = std::collections::VecDeque::<(f64, u32)>::new();
        let mut reserve = 110f64;
        let mut cursor = None;
        let mut run = 0;
        let mut seen = false;
        for frame in 0..end * 60 / 1000 {
            let now = f64::from(frame) * 1000. / 60.;
            while let Some(e) = events.next_if(|e| (e.at - origin).as_secs_f64() * 1000. <= now) {
                let at = (e.at - origin).as_secs_f64() * 1000.;
                if let Some(&(last, ms)) = q.back() {
                    if e.ms <= ms {
                        continue;
                    }
                    let gap = at - last;
                    if gap > 350. || e.ms - ms > 300 {
                        q.clear();
                        cursor = None;
                    }
                    reserve = (reserve - if reserve > 125. { 0.45 } else { 2. })
                        .max(gap + if gap > 100. { 36. } else { 22. })
                        .clamp(100., 245.);
                }
                q.push_back((at, e.ms));
                if q.len() > 12 {
                    q.pop_front();
                }
                seen |= at >= f64::from(WARM);
            }
            let goal = now - reserve;
            let pos = cursor.map_or(goal, |prev: f64| prev + (goal - prev).clamp(850. / 60., 1150. / 60.));
            cursor = Some(pos);
            if now < f64::from(WARM) {
                continue;
            }
            frames += 1;
            if q.back().is_none_or(|(at, _)| now - at > 500.) {
                empty += 1;
            }
            if q.front().is_none_or(|&(_, ms)| f64::from(ms) > pos)
                || q.back().is_none_or(|&(_, ms)| f64::from(ms) <= pos)
            {
                dry += 1;
                run += 1;
                worst = worst.max(run);
            } else {
                run = 0;
            }
        }
        served += usize::from(seen);
    }
    println!(
        "centre on-foot served={served}/{lanes} unavailable={empty}/{frames} dry_incl_unavailable={dry}/{frames} dry_active_pct={:.2} worst_incl_unavailable_frames={worst}",
        100. * f64::from(dry - empty) / f64::from(frames - empty)
    );
}

#[test]
#[ignore = "offline crowd meter; run alone"]
fn crowd_meter() {
    let seconds = std::env::var("METER_SECONDS").ok().map(|s| s.parse::<u32>().unwrap()).unwrap_or(10);
    assert!((3..=60).contains(&seconds));
    let frames = speech();
    run(30, seconds, false, 3, &frames);
    if std::env::var_os("METER_TARGET_ONLY").is_some() { return; }
    // METER_GRID: 10, 20 and 30 together and spread, with no talkers and three.
    if std::env::var_os("METER_GRID").is_some() {
        for (n, spread, talkers) in [10, 20, 30].into_iter().flat_map(|n| [(n, false), (n, true)])
            .flat_map(|(n, spread)| [(n, spread, 0), (n, spread, 3)]) {
            if (n, spread, talkers) != (30, false, 3) { run(n, seconds, spread, talkers, &frames); }
        }
        return;
    }
    // METER_ONLY=10,20,30: those crowds packed together, and no spread case.
    let only: Option<Vec<usize>> = std::env::var("METER_ONLY").ok()
        .map(|s| s.split(',').map(|n| n.trim().parse().unwrap()).collect());
    for (n, spread) in [(10, false), (20, false), (30, false), (40, false), (30, true)] {
        if only.as_ref().is_some_and(|o| spread || !o.contains(&n)) { continue }
        for talkers in [0, 3, 8] {
            // The target case ran first.
            if (n, spread, talkers) != (30, false, 3) { run(n, seconds, spread, talkers, &frames); }
        }
    }
}
