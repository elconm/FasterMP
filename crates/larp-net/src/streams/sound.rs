//! A sound a server sends: Ogg Opus (`.opus`, RFC 7845), what `ffmpeg -c:a libopus` and
//! `opusenc` write. The game never reads this file. FasterMP plays it with its own Opus decoder,
//! the pure Rust one that already decodes other players' voices.
//!
//! [`check`] reads every page and packet before a file is offered or played: one logical stream,
//! pages in order with their CRCs, the two Opus headers where they must be, every packet a whole
//! Opus packet whose own first bytes say how long it is, and positions that add up. Only mono and
//! stereo (channel mapping 0), at most ten minutes.
#![forbid(unsafe_code)]

/// The most a sound file may take.
pub const MAX_BYTES: usize = 32 << 20;
/// The longest a sound may play.
pub const MAX_SECONDS: u64 = 600;
/// Opus counts time at 48 kHz, whatever the sound was made at.
pub const RATE: u64 = 48_000;
/// 120 ms at 510 kb/s, the most Opus codes in one packet, rounded up.
const MAX_PACKET: usize = 7680;
const MAX_TAGS: usize = 64 << 10;
const BOS: u8 = 2;
const EOS: u8 = 4;
const CONTINUED: u8 = 1;
const NO_POSITION: u64 = u64::MAX;

type Checked<T> = Result<T, &'static str>;

/// What a good sound file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub channels: u8,
    /// Samples (at 48 kHz) at the start that are not played.
    pub pre_skip: u16,
    /// Samples (at 48 kHz) that are played.
    pub samples: u64,
    pub packets: usize,
}

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut r = (i as u32) << 24;
        let mut k = 0;
        while k < 8 {
            r = if r & 0x8000_0000 != 0 {
                (r << 1) ^ 0x04C1_1DB7
            } else {
                r << 1
            };
            k += 1;
        }
        t[i] = r;
        i += 1;
    }
    t
}
static CRC: [u32; 256] = crc_table();

/// The Ogg page checksum, over the page with its checksum field zeroed.
fn crc(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0, |c, &b| (c << 8) ^ CRC[((c >> 24) as u8 ^ b) as usize])
}

/// How many samples (at 48 kHz) an Opus packet holds, from its table-of-contents byte and frame
/// count (RFC 6716, 3.1 and 3.2), or why it is not a whole packet.
pub fn samples(packet: &[u8]) -> Checked<u32> {
    let toc = *packet.first().ok_or("an empty packet")?;
    let config = toc >> 3;
    let frame = match config {
        0..=11 => [480, 960, 1920, 2880][config as usize % 4],
        12..=15 => [480, 960][config as usize % 2],
        _ => [120, 240, 480, 960][config as usize % 4],
    };
    let frames = match toc & 3 {
        0 => 1,
        1 if (packet.len() - 1) % 2 == 0 => 2,
        2 if packet.len() >= 2 => 2,
        3 if packet.len() >= 2 && packet[1] & 0x3F != 0 => u32::from(packet[1] & 0x3F),
        _ => return Err("a packet whose length does not fit its frames"),
    };
    let n = frame * frames;
    if n > 5760 {
        return Err("a packet longer than 120 ms");
    }
    Ok(n)
}

fn head(p: &[u8]) -> Checked<(u8, u16)> {
    // Channel mapping 0 has no table: exactly 19 bytes.
    if p.len() != 19 || &p[..8] != b"OpusHead" || p[8] & 0xF0 != 0 {
        return Err("not an Opus header this reads");
    }
    let channels = p[9];
    if !(1..=2).contains(&channels) || p[18] != 0 {
        return Err("only mono and stereo sounds");
    }
    Ok((channels, u16::from_le_bytes([p[10], p[11]])))
}

fn tags(p: &[u8]) -> Checked<()> {
    if p.len() < 16 || &p[..8] != b"OpusTags" || p.len() > MAX_TAGS {
        return Err("no Opus tags, or tags larger than 64 KB");
    }
    // The tags are text the player never sees: only their lengths must add up.
    let word = |at: usize| -> Checked<usize> {
        Ok(u32::from_le_bytes(
            p.get(at..at + 4)
                .ok_or("tags shorter than they say")?
                .try_into()
                .unwrap(),
        ) as usize)
    };
    let mut at = 12 + word(8)?;
    let n = word(at)?;
    at += 4;
    for _ in 0..n {
        at = at
            .checked_add(4 + word(at)?)
            .ok_or("tags shorter than they say")?;
    }
    if at > p.len() {
        return Err("tags shorter than they say");
    }
    Ok(())
}

/// Checks a whole sound file: see the module's notes.
pub fn check(bytes: &[u8]) -> Checked<Summary> {
    walk(bytes, None)
}

/// Checks a whole sound file as [`check`] does, and gives its Opus packets in order, ready for a
/// decoder: the first `pre_skip` samples they make are not played, nor any past `samples` after
/// those.
pub fn packets(bytes: &[u8]) -> Checked<(Summary, Vec<Vec<u8>>)> {
    let mut out = Vec::new();
    let summary = walk(bytes, Some(&mut out))?;
    Ok((summary, out))
}

fn walk(bytes: &[u8], mut collect: Option<&mut Vec<Vec<u8>>>) -> Checked<Summary> {
    if bytes.len() > MAX_BYTES {
        return Err("larger than a sound may be");
    }
    let mut rest = bytes;
    let mut serial = None;
    let mut sequence = 0u32;
    let mut packet: Vec<u8> = Vec::new();
    let mut open = false;
    let mut packets = 0usize;
    let mut header: Option<(u8, u16)> = None;
    let mut tagged = false;
    let mut total = 0u64;
    let mut position = 0u64;
    let mut ended = false;
    while !rest.is_empty() {
        if ended {
            return Err("bytes after the last page");
        }
        if rest.len() < 27 || &rest[..4] != b"OggS" || rest[4] != 0 {
            return Err("not an Ogg page");
        }
        let flags = rest[5];
        let granule = u64::from_le_bytes(rest[6..14].try_into().unwrap());
        let page_serial = u32::from_le_bytes(rest[14..18].try_into().unwrap());
        let page_sequence = u32::from_le_bytes(rest[18..22].try_into().unwrap());
        let stated = u32::from_le_bytes(rest[22..26].try_into().unwrap());
        let segments = rest[26] as usize;
        let table = rest
            .get(27..27 + segments)
            .ok_or("a page shorter than it says")?;
        let body_len: usize = table.iter().map(|&s| s as usize).sum();
        let page_len = 27 + segments + body_len;
        let page = rest.get(..page_len).ok_or("a page shorter than it says")?;
        let mut zeroed = page.to_vec();
        zeroed[22..26].fill(0);
        if crc(&zeroed) != stated {
            return Err("a page whose checksum is wrong");
        }
        if flags & !(BOS | EOS | CONTINUED) != 0 {
            return Err("a page with unknown flags");
        }
        let first = serial.is_none();
        if first != (flags & BOS != 0) || *serial.get_or_insert(page_serial) != page_serial {
            return Err("more than one stream, or a start mark out of place");
        }
        if page_sequence != sequence {
            return Err("pages out of order or missing");
        }
        sequence = sequence.wrapping_add(1);
        if open != (flags & CONTINUED != 0) {
            return Err("a packet carried over pages without the mark, or the mark without one");
        }
        ended = flags & EOS != 0;
        // The packets this page finishes.
        let mut done = Vec::new();
        let mut body = &page[27 + segments..];
        for &len in table {
            let (part, after) = body.split_at(len as usize);
            body = after;
            if packet.len() + part.len() > MAX_PACKET.max(MAX_TAGS) {
                return Err("a packet larger than it may be");
            }
            packet.extend_from_slice(part);
            open = len == 255;
            if !open {
                done.push(std::mem::take(&mut packet));
            }
        }
        // The headers each have pages of their own: the first page holds only the Opus header,
        // and the sound begins on the page after the tags end.
        let in_headers = !tagged;
        let mut finished_audio = false;
        for (i, p) in done.iter().enumerate() {
            match (header, tagged) {
                (None, _) => {
                    if !first || done.len() != 1 || open || granule != 0 {
                        return Err("the Opus header is not alone on the first page");
                    }
                    header = Some(head(p)?);
                }
                (Some(_), false) => {
                    if i + 1 != done.len() || open || granule != 0 {
                        return Err("sound on the page the tags end on");
                    }
                    tags(p)?;
                    tagged = true;
                }
                (Some(_), true) => {
                    if p.len() > MAX_PACKET {
                        return Err("a packet larger than it may be");
                    }
                    total += u64::from(samples(p)?);
                    packets += 1;
                    if let Some(out) = collect.as_deref_mut() {
                        out.push(p.clone());
                    }
                    finished_audio = true;
                }
            }
        }
        if finished_audio {
            // A page's position is the sound's length up to the last packet it finishes. The last
            // page may say less: the end of the last packet is not played.
            if granule == NO_POSITION
                || granule <= position
                || granule > total
                || (!ended && granule != total)
            {
                return Err("positions that do not add up");
            }
            position = granule;
        } else if done.is_empty() && granule != NO_POSITION && !(in_headers && granule == 0) {
            return Err("a position on a page that finishes no packet");
        }
        if total > (MAX_SECONDS + 1) * RATE {
            return Err("longer than a sound may play");
        }
        rest = &rest[page_len..];
    }
    let (channels, pre_skip) = header.ok_or("no Opus header")?;
    if !ended || open || !tagged || packets == 0 {
        return Err("a sound that does not end, or has no sound");
    }
    let played = position
        .checked_sub(u64::from(pre_skip))
        .filter(|&n| n > 0)
        .ok_or("a sound shorter than its start")?;
    if played > MAX_SECONDS * RATE {
        return Err("longer than a sound may play");
    }
    Ok(Summary {
        channels,
        pre_skip,
        samples: played,
        packets,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One Ogg page around these packets (each finished on it).
    fn page(flags: u8, granule: u64, sequence: u32, packets: &[&[u8]]) -> Vec<u8> {
        let mut table = Vec::new();
        let mut body = Vec::new();
        for p in packets {
            let mut n = p.len();
            while n >= 255 {
                table.push(255);
                n -= 255;
            }
            table.push(n as u8);
            body.extend_from_slice(p);
        }
        let mut out = b"OggS".to_vec();
        out.extend([0, flags]);
        out.extend(granule.to_le_bytes());
        out.extend(7u32.to_le_bytes());
        out.extend(sequence.to_le_bytes());
        out.extend([0; 4]);
        out.push(table.len() as u8);
        out.extend(table);
        out.extend(body);
        let c = crc(&out);
        out[22..26].copy_from_slice(&c.to_le_bytes());
        out
    }

    fn opus_head(channels: u8, pre_skip: u16) -> Vec<u8> {
        let mut h = b"OpusHead".to_vec();
        h.extend([1, channels]);
        h.extend(pre_skip.to_le_bytes());
        h.extend(48_000u32.to_le_bytes());
        h.extend([0, 0, 0]);
        h
    }

    fn opus_tags() -> Vec<u8> {
        let mut t = b"OpusTags".to_vec();
        t.extend(4u32.to_le_bytes());
        t.extend(b"test");
        t.extend(0u32.to_le_bytes());
        t
    }

    /// A real sound: `seconds` of a tone, encoded by the Opus encoder FasterMP has, in pages of
    /// ten 20 ms packets.
    pub(crate) fn tone(channels: u8, seconds: f32) -> Vec<u8> {
        use opus_pure::{Application, OpusEncoder};
        let mut e = OpusEncoder::new(48_000, channels as usize, Application::Audio).unwrap();
        let frames = (seconds * 50.) as usize;
        let mut packets = Vec::new();
        for f in 0..frames {
            let pcm: Vec<f32> = (0..960 * channels as usize)
                .map(|i| ((f * 960 + i / channels as usize) as f32 * 0.06).sin() * 0.3)
                .collect();
            let mut out = vec![0u8; 4000];
            let n = e.encode(&pcm, 960, &mut out).unwrap();
            out.truncate(n);
            packets.push(out);
        }
        let mut file = page(BOS, 0, 0, &[&opus_head(channels, 312)]);
        file.extend(page(0, 0, 1, &[&opus_tags()]));
        let chunks: Vec<_> = packets.chunks(10).collect();
        let mut granule = 0;
        for (i, chunk) in chunks.iter().enumerate() {
            granule += 960 * chunk.len() as u64;
            let last = i + 1 == chunks.len();
            let refs: Vec<&[u8]> = chunk.iter().map(Vec::as_slice).collect();
            file.extend(page(
                if last { EOS } else { 0 },
                granule,
                2 + i as u32,
                &refs,
            ));
        }
        file
    }

    #[test]
    fn the_packets_come_out_in_order_and_decode() {
        let file = tone(2, 0.4);
        let (summary, packets) = packets(&file).unwrap();
        assert_eq!(packets.len(), 20);
        assert_eq!(summary.packets, 20);
        let mut d = opus_pure::OpusDecoder::new(48_000, 2).unwrap();
        let mut pcm = vec![0.0f32; 5760 * 2];
        let total: usize = packets.iter().map(|p| d.decode(p, 5760, &mut pcm).unwrap()).sum();
        assert_eq!(total as u64, summary.samples + u64::from(summary.pre_skip));
        assert!(super::packets(&file[..file.len() - 1]).is_err());
    }

    #[test]
    fn a_real_opus_file_is_read_through() {
        let s = check(&tone(2, 1.0)).unwrap();
        assert_eq!(
            s,
            Summary {
                channels: 2,
                pre_skip: 312,
                samples: 48_000 - 312,
                packets: 50
            }
        );
        assert_eq!(check(&tone(1, 0.5)).unwrap().channels, 1);
    }

    #[test]
    fn every_cut_and_every_flipped_byte_is_refused() {
        let good = tone(1, 0.2);
        assert!(check(&good).is_ok());
        for n in 0..good.len() {
            assert!(check(&good[..n]).is_err(), "cut at {n}");
        }
        // The checksum covers every byte of a page but its own field: no change gets through.
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0x10;
            assert!(check(&bad).is_err(), "byte {at}");
        }
    }

    #[test]
    fn headers_out_of_place_or_unknown_are_refused() {
        let audio = |seq| page(EOS, 960, seq, &[&[0xF8, 0xFF, 0xFE]]);
        let ok = [
            page(BOS, 0, 0, &[&opus_head(1, 0)]),
            page(0, 0, 1, &[&opus_tags()]),
            audio(2),
        ]
        .concat();
        assert!(check(&ok).is_ok());
        // Both headers on one page.
        let shared = [page(BOS, 0, 0, &[&opus_head(1, 0), &opus_tags()]), audio(1)].concat();
        assert!(check(&shared).is_err());
        // Sound on the tags' page.
        let early = [
            page(BOS, 0, 0, &[&opus_head(1, 0)]),
            page(EOS, 960, 1, &[&opus_tags(), &[0xF8, 0xFF, 0xFE]]),
        ]
        .concat();
        assert!(check(&early).is_err());
        // Six channels, or a channel table.
        let mut six = opus_head(6, 0);
        six[18] = 1;
        assert!(
            check(
                &[
                    page(BOS, 0, 0, &[&six]),
                    page(0, 0, 1, &[&opus_tags()]),
                    audio(2)
                ]
                .concat()
            )
            .is_err()
        );
        // A second stream's start mark, and no start mark at all.
        let twice = [
            page(BOS, 0, 0, &[&opus_head(1, 0)]),
            page(BOS, 0, 1, &[&opus_tags()]),
            audio(2),
        ]
        .concat();
        assert!(check(&twice).is_err());
        let none = [
            page(0, 0, 0, &[&opus_head(1, 0)]),
            page(0, 0, 1, &[&opus_tags()]),
            audio(2),
        ]
        .concat();
        assert!(check(&none).is_err());
        // A page after the end mark.
        assert!(check(&[ok.clone(), audio(3)].concat()).is_err());
        // Pages out of order.
        let skipped = [
            page(BOS, 0, 0, &[&opus_head(1, 0)]),
            page(0, 0, 2, &[&opus_tags()]),
            audio(3),
        ]
        .concat();
        assert!(check(&skipped).is_err());
    }

    #[test]
    fn positions_must_add_up() {
        let start = [
            page(BOS, 0, 0, &[&opus_head(1, 0)]),
            page(0, 0, 1, &[&opus_tags()]),
        ]
        .concat();
        let packet: &[u8] = &[0xF8, 0xFF, 0xFE]; // CELT 20 ms, one frame: 960 samples.
        let file = |pages: Vec<Vec<u8>>| [start.clone(), pages.concat()].concat();
        assert!(
            check(&file(vec![
                page(0, 960, 2, &[packet]),
                page(EOS, 1920, 3, &[packet])
            ]))
            .is_ok()
        );
        assert!(
            check(&file(vec![
                page(0, 960, 2, &[packet]),
                page(EOS, 1500, 3, &[packet])
            ]))
            .is_ok(),
            "the last page may trim"
        );
        assert!(
            check(&file(vec![
                page(0, 900, 2, &[packet]),
                page(EOS, 1920, 3, &[packet])
            ]))
            .is_err(),
            "only the last"
        );
        assert!(
            check(&file(vec![
                page(0, 960, 2, &[packet]),
                page(EOS, 1921, 3, &[packet])
            ]))
            .is_err(),
            "more than there is"
        );
        assert!(
            check(&file(vec![
                page(0, 960, 2, &[packet]),
                page(EOS, 960, 3, &[packet])
            ]))
            .is_err(),
            "not forwards"
        );
        // Longer than ten minutes, at the stated positions.
        let long = 601 * RATE;
        assert!(check(&file(vec![page(EOS, long, 2, &[packet])])).is_err());
    }

    #[test]
    fn a_packet_must_be_a_whole_opus_packet() {
        assert_eq!(samples(&[0xF8]), Ok(960));
        assert_eq!(samples(&[0x00]), Ok(480), "SILK 10 ms");
        assert!(samples(&[0x0B]).is_err(), "code 3 needs its count byte");
        assert_eq!(samples(&[0x1B, 2]), Ok(5760), "SILK 60 ms, two frames");
        assert!(samples(&[]).is_err());
        assert!(
            samples(&[0xF9, 1]).is_err(),
            "two equal frames need an even body"
        );
        assert_eq!(samples(&[0xF9, 1, 2, 3, 4]), Ok(1920));
        assert!(samples(&[0xFA]).is_err(), "code 2 needs a length byte");
        assert!(samples(&[0xFB, 0]).is_err(), "code 3 with no frames");
        assert_eq!(samples(&[0xFB, 6]), Ok(5760));
        assert!(samples(&[0xFB, 7]).is_err(), "over 120 ms");
    }
}
