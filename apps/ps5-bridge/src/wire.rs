// SPDX-License-Identifier: GPL-3.0-or-later
//! SXB1's newer messages (types 7-12, see PROTOCOL.md): what the server's
//! scripts show, the PS5's controller, and hits both ways.

use crate::host::{Panel, Tone, ToPs5};

pub const T_PANEL: u8 = 7;
pub const T_NOTIFY: u8 = 8;
pub const T_CMD: u8 = 9;
pub const T_PAD: u8 = 10;
pub const T_HIT: u8 = 11;
/// PS5 -> bridge (M15b): u8 flags (1 = typed and sent, 2 = cancelled), u8 len, UTF-8 text from the PS5 keyboard.
pub const T_TEXT: u8 = 12;
/// PS5 -> bridge (Leonida Duo M15b5): u8 0, u16 320, 320 x i16: 20 ms of the PS5's mic, 16 kHz mono.
pub const T_MIC: u8 = 13;
/// Bridge -> PS5: u8 flags (1: push-to-talk held), u16 n, n x i16 at 16 kHz mono to play (n 0: flags only).
pub const T_SPEAK: u8 = 14;

pub const CMD_SKIN: u8 = 1;
pub const CMD_TELEPORT: u8 = 2;
pub const CMD_DAMAGE: u8 = 3;
pub const CMD_CAPTURE: u8 = 4;

/// The most bytes of one PANEL part (rows past it go in the next part).
const PART: usize = 1100;
/// The most bytes of a span's text on the wire.
const SPAN_TEXT: usize = 120;

fn header(t: u8) -> Vec<u8> {
    let mut b = Vec::with_capacity(256);
    b.extend_from_slice(b"SXB1");
    b.push(t);
    b
}

/// `s` cut to at most `max` bytes, at a character's edge.
fn cut(s: &str, max: usize) -> &[u8] {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s.as_bytes()[..end]
}

fn row_bytes(band: u8, spans: &[(u16, String, Tone)]) -> Vec<u8> {
    let mut b = vec![band, spans.len().min(32) as u8];
    for (col, text, tone) in spans.iter().take(32) {
        b.push((*col).min(255) as u8);
        match tone {
            Tone::Named(n) => b.push(*n),
            Tone::Rgb(r, g, bl) => b.extend_from_slice(&[255, *r, *g, *bl]),
        }
        let t = cut(text, SPAN_TEXT);
        b.push(t.len() as u8);
        b.extend_from_slice(t);
    }
    b
}

/// A panel as one or more datagrams:
/// u8 surface, u16 serial, u8 part, u8 parts, u8 columns, u8 first_row,
/// u8 rows_here, then each row (u8 band, u8 spans, each span: u8 column,
/// u8 tone (0-7 named, 255 then r g b), u8 len, text). Hidden: parts = 0.
pub fn panel(surface: u8, serial: u16, p: Option<&Panel>) -> Vec<Vec<u8>> {
    let Some(p) = p else {
        let mut b = header(T_PANEL);
        b.push(surface);
        b.extend_from_slice(&serial.to_le_bytes());
        b.extend_from_slice(&[0, 0, 0, 0, 0]);
        return vec![b];
    };
    let rows: Vec<Vec<u8>> = p.rows.iter().map(|r| row_bytes(r.band, &r.spans)).collect();
    // group rows into parts
    let mut groups: Vec<(usize, Vec<&Vec<u8>>)> = vec![(0, Vec::new())];
    let mut size = 0;
    for (i, r) in rows.iter().enumerate() {
        if size + r.len() > PART && !groups.last().unwrap().1.is_empty() {
            groups.push((i, Vec::new()));
            size = 0;
        }
        size += r.len();
        groups.last_mut().unwrap().1.push(r);
    }
    let parts = groups.len().min(255) as u8;
    groups.iter().enumerate().take(255).map(|(i, (first, rs))| {
        let mut b = header(T_PANEL);
        b.push(surface);
        b.extend_from_slice(&serial.to_le_bytes());
        b.extend_from_slice(&[i as u8, parts, p.columns.min(255) as u8, *first as u8, rs.len() as u8]);
        for r in rs {
            b.extend_from_slice(r);
        }
        b
    }).collect()
}

/// u16 ms, u8 len, text.
pub fn notify(text: &str, ms: u32) -> Vec<u8> {
    let mut b = header(T_NOTIFY);
    b.extend_from_slice(&(ms.min(65_535) as u16).to_le_bytes());
    let t = cut(text, 240);
    b.push(t.len() as u8);
    b.extend_from_slice(t);
    b
}

pub fn to_ps5(serials: &mut [u16; 2], what: &ToPs5) -> Vec<Vec<u8>> {
    match what {
        ToPs5::Panel(s, p) => {
            let k = (*s as usize).min(1);
            serials[k] = serials[k].wrapping_add(1);
            panel(*s, serials[k], p.as_ref())
        }
        ToPs5::Notify(text, ms) => vec![notify(text, *ms)],
        ToPs5::Skin(model) => {
            let mut b = header(T_CMD);
            b.push(CMD_SKIN);
            b.extend_from_slice(&model.unwrap_or(0).to_le_bytes());
            vec![b]
        }
        ToPs5::Teleport(p) => {
            let mut b = header(T_CMD);
            b.push(CMD_TELEPORT);
            for v in p {
                b.extend_from_slice(&v.to_le_bytes());
            }
            vec![b]
        }
    }
}

/// A hit on the PS5's player: u32 from (player id), i32 damage, u64 weapon,
/// i32 bone, u8 kind (larp-net ImpactKind order).
pub fn damage(from: u32, damage: i32, weapon: u64, bone: i32, kind: u8) -> Vec<u8> {
    let mut b = header(T_CMD);
    b.push(CMD_DAMAGE);
    b.extend_from_slice(&from.to_le_bytes());
    b.extend_from_slice(&damage.to_le_bytes());
    b.extend_from_slice(&weapon.to_le_bytes());
    b.extend_from_slice(&bone.to_le_bytes());
    b.push(kind);
    b
}

/// While on, the PS5 keeps its controller from the game (a box is open);
/// u8 on, u8 typing.
pub fn capture(on: bool, typing: bool) -> Vec<u8> {
    let mut b = header(T_CMD);
    b.extend_from_slice(&[CMD_CAPTURE, on as u8, typing as u8]);
    b
}

/// PS5 -> bridge PAD: u32 buttons held (PS layout).
pub fn get_pad(b: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(0..4)?.try_into().ok()?))
}

/// PS5 -> bridge HIT: our player hurt someone's puppet:
/// u32 target player, i32 damage, u64 weapon, i32 bone, u8 kind, f32 at[3].
pub struct Hit {
    pub target: u32,
    pub damage: i32,
    pub weapon: u64,
    pub bone: i32,
    pub kind: u8,
    pub at: [f32; 3],
}

pub fn get_hit(b: &[u8]) -> Option<Hit> {
    if b.len() < 33 {
        return None;
    }
    let u32_ = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let f = |i: usize| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let h = Hit {
        target: u32_(0),
        damage: u32_(4) as i32,
        weapon: u64::from_le_bytes(b[8..16].try_into().unwrap()),
        bone: u32_(16) as i32,
        kind: b[20],
        at: [f(21), f(25), f(29)],
    };
    (h.damage > 0 && h.damage <= 1000 && h.at.iter().all(|v| v.is_finite() && v.abs() < 100_000.0)).then_some(h)
}
