//! A look made to measure (`peds.place` with `pieces`): a list of pieces of the game's own
//! person catalogue, worn from the moment the ped is made.
//!
//! Putting a head on a ped that is there (`skin.outfit`) changes its skin and
//! its eyes, not its shape: every head is one mesh, and the game bends it
//! towards the head's own when the ped is made, and only then (title+0x278F750
//! is the one reader of the tag that names that mesh). So a face of one's own
//! needs a ped made with it.
//!
//! This is what the game does in its own CLONE_PED (title+0x1E703F0): it asks
//! for an outfit collection, fills it, closes it and asks for it to be loaded
//! (title+0x27993D0), and makes the ped with the twelve bytes that name it.
//! Filling is done with natives; closing has none that we know of, so this
//! works on the one build it was found in and does nothing on another.

use larp_mod_api::{Args, Mod};

use super::{BASE_VARIANT, base, call, read};

/// `_REQUEST_OUTFIT_COLLECTION()`: the handle of an empty one.
const REQUEST: u64 = 0xF3C8_7E2F_9F2F_F6B1;
/// `_INSERT_OUTFIT_COLLECTION_ITEM(collection, state << 32 | piece)`: whether
/// the piece is in a catalogue that is loaded, in that state. A model's own
/// catalogue is loaded with its peds.
const INSERT: u64 = 0x7022_29C7_0178_11F7;
/// `_RELEASE_OUTFIT_COLLECTION(collection)`.
const RELEASE: u64 = 0x8D7F_C247_5110_7432;

/// Closes a collection and asks for what is in it: (collection, why, two
/// callbacks of 32 bytes, all zero for none).
const CLOSE: usize = 0x279_93D0;
/// The collection behind a handle. It begins with the twelve bytes that name it.
const COLLECTION: usize = 0x277_2490;
const FIRST_BYTES: [(usize, [u8; 8]); 2] = [
    (CLOSE, [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec]),
    (COLLECTION, [0x0f, 0xb7, 0xc1, 0x3b, 0x05, 0x3b, 0x10, 0x13]),
];
/// Why it is asked for: what CLONE_PED passes for a script's.
const FOR_A_SCRIPT: u64 = 6;
/// The kind of a name, in its third word: 3 is a collection made at run time.
const KIND: u32 = 0xF;
const A_COLLECTION: u32 = 3;

/// The most pieces in one look. A dressed ped of the game's own has about 40.
pub(crate) const MOST_PIECES: usize = 64;
/// The longest text of one: two hashes and the colon.
const LONGEST: usize = 17;

/// A piece and the state it is worn in, as `"c83bab95"` (its first state) or
/// `"5f119040:1e2f0834"`.
fn piece(text: &str) -> Option<(u32, u32)> {
    let hash = |s: &str| {
        ((1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(s, 16).ok())
            .flatten()
            .filter(|&h| h != 0)
    };
    match text.split_once(':') {
        Some((item, state)) => Some((hash(item)?, hash(state)?)),
        None => Some((hash(text)?, BASE_VARIANT)),
    }
}

/// The pieces a script asks for: 1 to [`MOST_PIECES`], each once.
pub(crate) fn pieces(list: &[String]) -> Result<Vec<(u32, u32)>, String> {
    let mut out: Vec<(u32, u32)> = Vec::with_capacity(list.len().min(MOST_PIECES));
    for text in list {
        let p = piece(text).ok_or("a piece is up to 8 hex digits, or two of those with a colon")?;
        match out.iter().find(|o| o.0 == p.0) {
            Some(&o) if o == p => {}
            Some(_) => return Err(format!("{:08x} is there in two states", p.0)),
            None if out.len() == MOST_PIECES => return Err(format!("a look has at most {MOST_PIECES} pieces")),
            None => out.push(p),
        }
    }
    if out.is_empty() { Err("no pieces".into()) } else { Ok(out) }
}

/// [`pieces`] of a list as a script gave it: how many there are, and how long
/// each is, is looked at before any of it is copied.
pub(crate) fn pieces_of(list: &mlua::Table) -> Result<Vec<(u32, u32)>, String> {
    if list.raw_len() > MOST_PIECES {
        return Err(format!("a look has at most {MOST_PIECES} pieces"));
    }
    let mut out = Vec::with_capacity(list.raw_len());
    for i in 1..=list.raw_len() {
        let Ok(mlua::Value::String(text)) = list.raw_get::<mlua::Value>(i) else {
            return Err("pieces is a list of hex names".into());
        };
        if text.as_bytes().len() > LONGEST {
            return Err("a piece is up to 8 hex digits, or two of those with a colon".into());
        }
        out.push(text.to_string_lossy());
    }
    pieces(&out)
}

/// A closed collection. [`Made::release`] once the ped is there, or given up on.
#[derive(Debug, PartialEq)]
pub(crate) struct Made {
    handle: u32,
    /// What CREATE_PED takes it by.
    pub(crate) name: [u32; 3],
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotMade {
    /// Another build of the title.
    Build,
    /// These pieces are in no catalogue that is loaded. All of them are needed:
    /// without its head a ped has none.
    Unknown(Vec<u32>),
    /// The game gave no collection, or didn't close it.
    Game,
}

impl Made {
    /// What the next FasterMP needs to know it by ([`Made::from_words`]).
    pub(crate) fn words(&self) -> [u32; 4] {
        [self.handle, self.name[0], self.name[1], self.name[2]]
    }

    pub(crate) fn from_words([handle, a, b, c]: [u32; 4]) -> Option<Self> {
        (handle != 0 && usable_name([a, b, c])).then_some(Made { handle, name: [a, b, c] })
    }

    #[cfg(test)]
    pub(crate) fn for_test(name: [u32; 3]) -> Self {
        Made { handle: name[0], name }
    }

    pub(crate) fn release(self, m: &Mod) {
        m.call(RELEASE, &Args::new().uint(self.handle));
    }
}

fn usable_name(name: [u32; 3]) -> bool {
    name[0] != 0 && name[1] != 0 && name[2] & KIND == A_COLLECTION
}

pub(crate) fn make(m: &Mod, pieces: &[(u32, u32)]) -> Result<Made, NotMade> {
    let b = base().ok_or(NotMade::Build)?;
    if FIRST_BYTES.iter().any(|&(rva, bytes)| read::<[u8; 8]>(b + rva) != Some(bytes)) {
        return Err(NotMade::Build);
    }
    let handle = m.call(REQUEST, &Args::new()).map(|r| r.uint()).filter(|&h| h as u16 != u16::MAX && h != 0).ok_or(NotMade::Game)?;
    let made = Made { handle, name: [0; 3] };
    let unknown: Vec<u32> = pieces
        .iter()
        .filter(|&&(item, state)| {
            let both = u64::from(state) << 32 | u64::from(item);
            !m.call(INSERT, &Args::new().uint(handle).u64(both)).is_some_and(|r| r.bool())
        })
        .map(|p| p.0)
        .collect();
    if !unknown.is_empty() {
        made.release(m);
        return Err(NotMade::Unknown(unknown));
    }
    let (after, done) = ([0u64; 4], [0u64; 4]);
    // SAFETY: both functions were checked above; the callbacks are ours for the
    // length of the call, and the game copies them.
    let name = unsafe {
        let closed = call(b, CLOSE, [u64::from(handle), FOR_A_SCRIPT, after.as_ptr() as u64, done.as_ptr() as u64, 0, 0]) as u8 != 0;
        let at = call(b, COLLECTION, [u64::from(handle), 0, 0, 0, 0, 0]) as usize;
        closed.then(|| read::<[u32; 3]>(at)).flatten()
    };
    match name.filter(|&n| usable_name(n)) {
        Some(name) => Ok(Made { name, ..made }),
        None => {
            made.release(m);
            Err(NotMade::Game)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(list: &[&str]) -> Result<Vec<(u32, u32)>, String> {
        pieces(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn a_piece_has_a_state_and_the_first_one_by_default() {
        assert_eq!(asked(&["c83bab95", "5f119040:1e2f0834"]), Ok(vec![(0xc83b_ab95, BASE_VARIANT), (0x5f11_9040, 0x1e2f_0834)]));
        // Once is enough; two states of one piece are a mistake.
        assert_eq!(asked(&["1", "1", "1:44e21c90"]).unwrap().len(), 1);
        assert!(asked(&["1", "1:2"]).is_err());
    }

    #[test]
    fn what_is_no_piece_is_refused() {
        for bad in ["", "0", "0x12", "+12", "c83bab951", "hair", "12:", ":12", "12:0", "1:2:3", " 12"] {
            assert!(asked(&[bad]).is_err(), "{bad:?}");
        }
        assert!(asked(&[]).is_err());
    }

    #[test]
    fn a_look_has_a_limit() {
        let many: Vec<String> = (1..=MOST_PIECES as u32 + 1).map(|i| format!("{i:x}")).collect();
        assert_eq!(pieces(&many[..MOST_PIECES]).unwrap().len(), MOST_PIECES);
        assert!(pieces(&many).is_err());
    }

    #[test]
    fn a_list_too_long_or_too_big_is_refused_before_it_is_read() {
        let lua = mlua::Lua::new();
        let list = |code: &str| pieces_of(&lua.load(code).eval().unwrap());
        assert_eq!(list("{'c83bab95', '5f119040:1e2f0834'}").unwrap().len(), 2);
        assert!(list("table.create(65, '1')").unwrap_err().contains("at most"));
        assert!(list("{string.rep('1', 1000000)}").is_err());
        assert!(list("{12}").is_err() && list("{'1', {}}").is_err() && list("{}").is_err());
    }

    #[test]
    fn only_the_name_of_a_collection_is_passed_on() {
        assert!(usable_name([0x622743ee, 0x01face94, 0xff0f_0403]));
        // As one is before it is closed, and the name of a model's own look.
        assert!(!usable_name([0, 0, 0xff03_0025]));
        assert!(!usable_name([0x2f6863dd, 0x12345678, 0xff03_0414]));
    }
}
