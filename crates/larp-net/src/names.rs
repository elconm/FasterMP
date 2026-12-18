//! Names nobody should have to read: slurs, sexual and hateful words. A
//! server will not let one in, as it would any other name it refuses. A
//! player's game blanks plain swearing out instead (`Sh_tLord`, see
//! [`softened`]) and refuses only what that does not help: slurs, hate and
//! sexual violence.
//!
//! Names are short (3–16 letters, digits, spaces, `_` and `-`). A name is
//! read as its words (split at separators, and where a capital starts one),
//! digits read as the letters they stand for (`5h1t`) and letters typed
//! more than once read once (`fuuuck`). A word is looked for inside each of
//! the name's words, never across the gap between two (`Push It`, `Magic
//! Untold`), except where the pieces are single letters (`f_u_c_k`). Words
//! made of two (`blow job`) are looked for across one gap as well. Words
//! that are often part of harmless ones (`cock` in *peacock*) count only
//! standing alone, and words that are also names (`Dick`) only with another
//! that makes them crude. Nothing like this catches everything; it keeps
//! the obvious out.
//!
//! Chat lines are read the same way, a word at a time ([`masked`]), for
//! players who would rather not see swearing.

use std::borrow::Cow;

/// Why a server refuses such a name. It starts as other refusals of a
/// name do, so a player's game asks for another.
pub const REFUSED: &str = "Character name required: that name is not allowed. Choose another.";

/// Found anywhere inside one of the name's words.
const ANYWHERE: &[&str] = &[
    "fuck", "fvck", "phuck", "shit", "cunt", "nigger", "nigga", "nlgger", "faggot", "bitch",
    "biatch", "whore", "slut", "wank", "twat", "pussy", "penis", "vagina", "porn", "dildo",
    "hitler", "retard", "jizz", "rapist", "pedo", "paedo", "molest", "incest", "gestapo", "tranny",
    "shemale", "bollock", "bastard",
];

/// Made of two words: found inside one of the name's words, or starting
/// across the gap between two (`Blow Job`, `Big Dick`).
const JOINED: &[&str] = &[
    "motherf",
    "asshole",
    "ashole",
    "arsehole",
    "cocksuck",
    "blowjob",
    "handjob",
    "cumshot",
    "siegheil",
    "dickhead",
    "bigdick",
    "hugedick",
    "suckdick",
    "suckmydick",
    "mydick",
];

/// Found only as a word of their own.
const ALONE: &[&str] = &[
    "fuk", "fuq", "fck", "ass", "arse", "rape", "raped", "raper", "cock", "anal", "anus", "cum",
    "tit", "tits", "boob", "boobs", "sex", "nazi", "fag", "homo", "spic", "chink", "kike", "gook",
    "coon", "wop", "nig", "niga", "hoe", "thot", "nude", "nudes", "milf", "kkk",
];

/// Plain swearing: blanked out rather than refused ([`softened`]).
const SWEARING: &[&str] = &[
    "fuck", "fvck", "phuck", "fuk", "fuq", "fck", "shit", "cunt", "bitch", "biatch", "whore",
    "slut", "wank", "twat", "pussy", "penis", "vagina", "porn", "dildo", "jizz", "bollock",
    "bastard", "motherf", "asshole", "ashole", "arsehole", "cocksuck", "blowjob", "handjob",
    "cumshot", "dickhead", "bigdick", "hugedick", "suckdick", "suckmydick", "mydick", "ass",
    "arse", "cock", "anal", "anus", "cum", "tit", "boob", "sex", "hoe", "thot", "nude", "milf",
];

/// Harmless words an [`ANYWHERE`] word is part of.
const HARMLESS: &[&str] = &[
    "scunthorpe",
    "niggle",
    "shitake",
    "shiitake",
    "yoshit",
    "toshit",
    "hoshit",
    "sushit",
    "nigeria",
    "therapist",
    "penistone",
    "pedometer",
    "torpedo",
    "pedal",
    "pedant",
    "pedestal",
    "pedestrian",
    "pediatric",
    "encyclopedia",
];

/// The same, only where a word starts with it: elsewhere the first letter
/// is the end of something else.
const HARMLESS_AT_START: &[&str] = &["snigger", "swank", "speedo", "expedo"];

/// A word read with each run of one letter as one letter is still the word
/// looked for: always where it has no doubled letters, and where it is
/// long enough not to be another word.
fn singly(bad: &str) -> Option<String> {
    let single = once(bad);
    (single == bad || single.len() >= 5).then_some(single)
}

/// What a character stands for, when written for one: digits and symbols
/// for letters.
fn letter(c: char) -> Option<char> {
    Some(match c.to_ascii_lowercase() {
        '0' => 'o',
        '1' | '!' | '|' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' | '+' => 't',
        '8' => 'b',
        '9' => 'g',
        c if c.is_ascii_alphabetic() => c,
        _ => return None,
    })
}

/// The letters of a word.
fn letters(word: &str) -> String {
    word.chars().filter_map(letter).collect()
}

/// Each run of one letter read once.
fn once(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// The name's words: split at anything not a letter or digit, and where a
/// capital follows a small letter (`BigDick` is `big`, `dick`). Single
/// letters next to each other are one word (`f_u_c_k` is `fuck`).
fn words(name: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut word = String::new();
    let mut last_small = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() {
            pieces.push(std::mem::take(&mut word));
            last_small = false;
            continue;
        }
        if c.is_ascii_uppercase() && last_small {
            pieces.push(std::mem::take(&mut word));
        }
        last_small = c.is_ascii_lowercase();
        word.push(c);
    }
    pieces.push(word);
    let mut words: Vec<String> = Vec::new();
    let mut letters_run = false;
    for piece in pieces.iter().map(|w| letters(w)).filter(|w| !w.is_empty()) {
        let single = piece.len() == 1;
        match words.last_mut() {
            Some(last) if single && letters_run => last.push_str(&piece),
            _ => words.push(piece),
        }
        letters_run = single;
    }
    words
}

/// Whether `name` holds a word no name should, as written or with the
/// starts of two of its words swapped (`Nay Gigger`).
pub fn offensive(name: &str) -> bool {
    let words = words(name);
    if words.iter().any(|w| inside(w, |_| true) || alone(w, |_| true)) {
        return true;
    }
    words.windows(2).any(|pair| {
        across(&pair[0], &pair[1], |_| true)
            || swaps(&pair[0], &pair[1])
                .into_iter()
                .any(|(a, b)| whole(&a) || whole(&b))
    })
}

/// `name` with its swearing blanked out, the vowels of each such word made
/// `_`: a name any server takes. As it is if there is none; none if it
/// stays [`offensive`] whatever is blanked.
pub fn softened(name: &str) -> Option<String> {
    // Before anything is blanked, which could hide it (`Shitler`).
    if words(name).iter().any(|w| inside(w, refused)) {
        return None;
    }
    let mut name = name.to_owned();
    while offensive(&name) {
        let chars: Vec<char> = name.chars().collect();
        // The shortest pieces first: the word itself, not what is round it.
        let pieces = (3..=chars.len())
            .flat_map(|long| (0..=chars.len() - long).map(move |from| (from, from + long)));
        // A slur only looked for on its own may be joined to the swearing.
        let slur = |piece: &[char]| {
            let words = words(&piece.iter().collect::<String>());
            words.iter().any(|w| alone(w, refused))
        };
        let mut blanked = Vec::new();
        for (from, to) in pieces.filter(|&(from, to)| swearing(&chars[from..to])) {
            if slur(&chars[..from]) || slur(&chars[to..]) {
                return None;
            }
            blanked.extend(blank(&chars, from, to));
        }
        // Better the piece that settles it: `shit` in `Shiitake Shit`.
        let next = blanked.iter().find(|n| !offensive(n)).or(blanked.first());
        name = next?.clone();
    }
    Some(name)
}

/// Whether a word is refused, not blanked out.
fn refused(bad: &str) -> bool {
    !SWEARING.contains(&bad)
}

/// Whether these characters are a word of [`SWEARING`] and no more.
fn swearing(piece: &[char]) -> bool {
    let ends = [piece.first(), piece.last()];
    if !ends.iter().all(|c| c.is_some_and(|c| letter(*c).is_some())) {
        return false;
    }
    let piece: String = piece.iter().collect();
    let read = letters(&piece);
    SWEARING
        .iter()
        .any(|bad| read == *bad || singly(bad).is_some_and(|b| once(&read) == b))
        && offensive(&piece)
}

/// The vowels between the first and last of these characters made `_`, or
/// every letter between them where none is a vowel. None if there are none.
fn blank(chars: &[char], from: usize, to: usize) -> Option<String> {
    let between = || from + 1..to - 1;
    let vowel = |i: &usize| letter(chars[*i]).is_some_and(|c| "aeiouv".contains(c));
    let any = |i: &usize| letter(chars[*i]).is_some();
    let mut at: Vec<usize> = between().filter(vowel).collect();
    if at.is_empty() {
        at = between().filter(any).collect();
    }
    let mut out = chars.to_vec();
    at.iter().for_each(|i| out[*i] = '_');
    (!at.is_empty()).then(|| out.into_iter().collect())
}

/// Two words with their first letters swapped, and with the consonants
/// before their first vowels swapped (`Shy Fit`, `Fy Shit`).
fn swaps(a: &str, b: &str) -> Vec<(String, String)> {
    let split = |w: &str, at: usize| (w[..at].to_owned(), w[at..].to_owned());
    let onset = |w: &str| w.find(|c| "aeiouy".contains(c)).unwrap_or(w.len()).max(1);
    let mut out = Vec::new();
    for (i, j) in [(1, 1), (onset(a), onset(b))] {
        if i <= a.len() && j <= b.len() {
            let ((a1, a2), (b1, b2)) = (split(a, i), split(b, j));
            if a1 != b1 {
                out.push((b1.clone() + &a2, a1 + &b2));
            }
        }
    }
    out
}

/// `word` as written and read once, harmless words in it taken out.
fn readings(word: &str) -> [String; 2] {
    let clear = |s: &str| {
        let start = HARMLESS_AT_START
            .iter()
            .find_map(|h| s.strip_prefix(h).or_else(|| s.strip_prefix(once(h).as_str())));
        let mut s = start.unwrap_or(s).to_owned();
        for harmless in HARMLESS {
            s = s.replace(harmless, " ");
            s = s.replace(&once(harmless), " ");
        }
        s
    };
    [clear(word), clear(&once(word))]
}

/// Whether a word of [`ANYWHERE`] or [`JOINED`], of those that `count`, is
/// inside `word`.
fn inside(word: &str, count: fn(&str) -> bool) -> bool {
    let [all, single] = readings(word);
    ANYWHERE
        .iter()
        .chain(JOINED)
        .filter(|bad| count(bad))
        .any(|bad| all.contains(bad) || singly(bad).is_some_and(|b| single.contains(&b)))
}

/// Whether `word` is one of [`ALONE`], of those that `count`.
fn alone(word: &str, count: fn(&str) -> bool) -> bool {
    let single = once(word);
    ALONE.iter().filter(|bad| count(bad)).any(|bad| {
        word == *bad || word.strip_suffix('s') == Some(bad) || (once(bad) == *bad && single == *bad)
    })
}

/// Whether `word` is, whole, a word of [`ANYWHERE`] (or more than one).
fn whole(word: &str) -> bool {
    let single = once(word);
    ANYWHERE.iter().any(|bad| {
        word == *bad
            || word.strip_suffix('s') == Some(bad)
            || singly(bad).is_some_and(|b| single == b)
    })
}

/// Whether a word of [`JOINED`], of those that `count`, starts in `a` and
/// runs on into `b`.
fn across(a: &str, b: &str, count: fn(&str) -> bool) -> bool {
    [(a.to_owned(), b.to_owned()), (once(a), once(b))]
        .iter()
        .any(|(a, b)| {
            let joined = format!("{a}{b}");
            JOINED.iter().filter(|bad| count(bad)).any(|bad| {
                bad.len() > a.len() && bad.starts_with(a.as_str()) && joined.starts_with(bad)
            })
        })
}

/// A chat line with its swearing starred out but for the first letter
/// (`f***`), and slurs and hate starred out whole. As it is if it has
/// none.
///
/// Each word of the line is read as [`offensive`] reads a name. Words are
/// not swapped round (`Shy Fit`): a line has far more pairs of words than
/// a name, and most would be harmless. They are only joined where a word
/// runs on into the next (`blow job`), or the letters stand alone
/// (`f u c k`).
pub fn masked(line: &str) -> Cow<'_, str> {
    // The line's words as typed: runs of anything but spaces.
    let mut spans = Vec::new();
    let mut start = None;
    for (at, c) in line.char_indices().chain([(line.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                spans.push((from, at));
                start = None;
            }
            _ => {}
        }
    }
    let read: Vec<Vec<String>> = spans.iter().map(|&(a, b)| words(&line[a..b])).collect();
    let bad = |w: &str, count: fn(&str) -> bool| inside(w, count) || alone(w, count);
    // Per word: none, or whether it is starred out whole.
    let mut marks: Vec<Option<bool>> = vec![None; spans.len()];
    let mark = |marks: &mut Vec<Option<bool>>, i: usize, whole: bool| {
        marks[i] = Some(marks[i].unwrap_or(false) || whole);
    };
    for (i, words) in read.iter().enumerate() {
        if words.iter().any(|w| bad(w, refused)) {
            mark(&mut marks, i, true);
        } else if words.iter().any(|w| bad(w, |_| true)) {
            mark(&mut marks, i, false);
        }
    }
    for i in 1..spans.len() {
        let (Some(a), Some(b)) = (read[i - 1].last(), read[i].first()) else {
            continue;
        };
        if across(a, b, |_| true) {
            let whole = across(a, b, refused);
            mark(&mut marks, i - 1, whole);
            mark(&mut marks, i, whole);
        }
    }
    // Letters typed one at a time: the first kept, as in a word.
    let single = |i: usize| matches!(read[i].as_slice(), [w] if w.len() == 1);
    let mut i = 0;
    while i < spans.len() {
        let run = (i..spans.len()).take_while(|&j| single(j)).count();
        if run >= 3 {
            let joined: String = read[i..i + run].iter().map(|w| w[0].as_str()).collect();
            if bad(&joined, |_| true) {
                mark(&mut marks, i, bad(&joined, refused));
                (i + 1..i + run).for_each(|j| mark(&mut marks, j, true));
            }
        }
        i += run.max(1);
    }
    if marks.iter().all(Option::is_none) {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len());
    let mut last = 0;
    for (&(a, b), mark) in spans.iter().zip(&marks) {
        out.push_str(&line[last..a]);
        match mark {
            Some(whole) => out.push_str(&starred(&line[a..b], *whole)),
            None => out.push_str(&line[a..b]),
        }
        last = b;
    }
    out.push_str(&line[last..]);
    Cow::Owned(out)
}

/// A word starred out from its first letter or digit to its last, keeping
/// the first unless `whole`. What is round it (`"`, `!!`) stays.
fn starred(word: &str, whole: bool) -> String {
    let chars: Vec<char> = word.chars().collect();
    let Some(first) = chars.iter().position(|c| c.is_alphanumeric()) else {
        return word.to_owned();
    };
    let last = chars
        .iter()
        .rposition(|c| c.is_alphanumeric())
        .unwrap_or(first);
    let keep = |i: usize| i < first || i > last || (i == first && !whole);
    chars
        .iter()
        .enumerate()
        .map(|(i, c)| if keep(i) { *c } else { '*' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swearing_in_chat_is_starred_out() {
        for (line, shown) in [
            ("what the fuck", "what the f***"),
            ("FUCK!!!", "F***!!!"),
            ("you are 5h1t", "you are 5***"),
            ("fuuuuck off", "f****** off"),
            ("Shit's broken", "S***** broken"),
            ("f_u_c_k this", "f****** this"),
            ("f u c k you", "f * * * you"),
            ("nice blow job", "nice b*** j**"),
            ("bad ass car", "bad a** car"),
            ("\"bitch\", he said", "\"b****\", he said"),
            ("  two  spaces  shit  ", "  two  spaces  s***  "),
            ("fuck 😀 ok", "f*** 😀 ok"),
        ] {
            assert_eq!(masked(line), shown, "{line}");
        }
    }

    #[test]
    fn slurs_in_chat_are_starred_out_whole() {
        for (line, shown) in [
            ("you n1gg3r", "you ******"),
            ("sieg heil", "**** ****"),
            ("Hitler99 was here", "******** was here"),
        ] {
            assert_eq!(masked(line), shown, "{line}");
        }
    }

    #[test]
    fn ordinary_chat_is_left_alone() {
        for line in [
            "",
            "hi all, anyone up for a race?",
            "Scunthorpe is lovely in spring",
            "the assassin had a classic peacock",
            "my therapist likes shiitake",
            "a b c d e",
            "I was shy, fit and happy",
            "Push it to the limit",
            "Dick Tracy is on at 8",
            "torpedo the pedestrian crossing",
            "Cocktail at the Titan bar, Sussex",
        ] {
            assert!(
                matches!(masked(line), Cow::Borrowed(_)),
                "{line}: {}",
                masked(line)
            );
        }
    }

    #[test]
    fn plain_and_disguised_words_are_caught() {
        for name in [
            "fuck",
            "FuckYou",
            "f_u_c_k",
            "fuuuuck",
            "Sh1tHead",
            "5hit",
            "n1gg3r",
            "Big Dick",
            "BigDick",
            "big_dick",
            "Dickhead",
            "Blow Job",
            "Sieg Heil",
            "Mother Fucker",
            "F U C K",
            "xX-rape-Xx",
            "Hitler99",
            "a55hole",
            "CUNT",
            "ass",
            "Nazis",
            "fuk",
            "Niiigger",
            "KKK",
            "Nay Gigger",
            "nay_gigger",
            "NayGigger",
            "N4y G1gg3r",
            "Hat Bitch",
            "Cool Runt",
        ] {
            assert!(offensive(name), "{name} let through");
        }
    }

    #[test]
    fn swearing_is_blanked_out() {
        for (name, shown) in [
            ("fuck", "f_ck"),
            ("ShitLord", "Sh_tLord"),
            ("5h1t", "5h_t"),
            ("fuuuuck", "f____ck"),
            ("Big Dick", "B_g D_ck"),
            ("Bad Ass", "Bad A_s"),
            ("Bastard99", "B_st_rd99"),
            ("f_u_c_k", "f_____k"),
            ("Shiitake Shit", "Shiitake Sh_t"),
            ("Fuck This Shit", "F_ck This Sh_t"),
            ("Scunthorpe", "Scunthorpe"),
            ("Night Rider", "Night Rider"),
        ] {
            assert_eq!(softened(name).as_deref(), Some(shown), "{name}");
        }
    }

    #[test]
    fn slurs_and_hate_are_still_refused() {
        for name in [
            "n1gg3r", "Niiigger", "Nay Gigger", "Faggot", "Hitler99", "KKK", "Sieg Heil",
            "xX-rape-Xx", "Pedo Bear", "Shit Nigga", "Nazis", "Shitler",
        ] {
            assert_eq!(softened(name), None, "{name}");
        }
        // Joined to swearing, either way round.
        for bad in ANYWHERE.iter().chain(JOINED).chain(ALONE).filter(|w| refused(w)) {
            for swear in ANYWHERE.iter().filter(|w| !refused(w)) {
                for name in [format!("{swear}{bad}"), format!("{bad}{swear}"), format!("{bad} {swear}")] {
                    assert_eq!(softened(&name), None, "{name}");
                }
            }
        }
    }

    #[test]
    fn a_softened_name_is_one_servers_take() {
        for word in SWEARING {
            for name in [(*word).to_owned(), format!("Big {word}"), format!("x{word}x"), word.to_uppercase()] {
                let Some(soft) = softened(&name) else { panic!("{name} refused") };
                let ends = [soft.chars().next(), soft.chars().last()];
                assert!(!offensive(&soft) && soft.len() == name.len(), "{name}: {soft}");
                assert!(ends.iter().all(|c| c.is_some_and(|c| c.is_ascii_alphanumeric())), "{name}: {soft}");
            }
        }
    }

    #[test]
    fn ordinary_names_are_left_alone() {
        for name in [
            "Sam",
            "Scunthorpe",
            "Peacock",
            "Hancock",
            "Dickens",
            "grape juice",
            "Assassin",
            "Classic",
            "Bass Player",
            "Therapist",
            "Cumberland",
            "Analyst",
            "Titan",
            "Sussex",
            "Nigel",
            "Shiitake",
            "Torpedo",
            "Cocktail",
            "Japan",
            "Mike_92",
            "Night Rider",
            "Essex",
            "Bob",
            "Bobs",
            "As Is",
            "Fukuda",
            "Yoshitaka",
            "Swanky",
            "Snigger",
            "Speedo",
            "Penistone",
            "Pedro",
            "Nigeria",
            "Nick Gigs",
            "Gay Pride",
            "Sun Cut",
            "Big Ben",
            "Hot Rod",
            "Fast Car",
            "Push It",
            "Finish It",
            "Sushi Time",
            "Matsushita",
            "Josh Itoh",
            "Magic Untold",
            "Snow White",
            "Dick Tracy",
            "Dick",
            "Moby Dick",
            "Phil Dickson",
        ] {
            assert!(!offensive(name), "{name} refused");
        }
    }
}
