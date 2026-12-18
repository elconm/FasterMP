//! `label.set` and `label.clear`: text a resource draws at a place in the
//! world. This file keeps what resources asked for and the rules about it;
//! it never touches the game. The nameplates' painter draws what
//! [`nearest`] picks, from the same rectangle budget, picture cache and
//! layout as the names (`nameplates.rs`, `ui/plates.rs`): names first, then
//! labels nearest first, and a label with no room is left out of that frame.
//!
//! A label is drawn by this player's game only. Nothing goes over the
//! network, so it works with any server.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// Labels one resource can have.
pub(crate) const MAX_PER_RESOURCE: usize = 32;
/// Labels all resources can have together.
pub(crate) const MAX_ALL: usize = 128;
/// The longest text, in characters.
pub(crate) const MAX_CHARS: usize = 64;
/// How far away a label shows when its resource gives no range, in metres.
pub(crate) const DEFAULT_RANGE: f32 = 10.0;
/// The farthest any label shows, in metres: larger ranges are refused.
pub(crate) const MAX_RANGE: f32 = 50.0;
/// The most labels drawn in a frame: the nearest that are on the screen.
pub(crate) const MAX_SHOWN: usize = 6;
/// The nearest labels looked at for the screen to find [`MAX_SHOWN`]: some
/// are behind the player.
pub(crate) const MAX_LOOKED: usize = 16;
/// The longest string id, in bytes.
pub(crate) const MAX_ID_BYTES: usize = 64;
/// The farthest from the origin on any axis a label can be.
const REACH: f32 = 100_000.0;

/// A label's name within its resource: a string or a whole number.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Id {
    Number(i64),
    Text(String),
}

/// An [`Id`] as a script gave it, so asking about one that exists makes
/// nothing.
#[derive(Clone, Copy, Debug)]
pub(crate) enum IdRef<'a> {
    Number(i64),
    Text(&'a str),
}

impl IdRef<'_> {
    pub(crate) fn is(self, id: &Id) -> bool {
        match (self, id) {
            (IdRef::Number(a), Id::Number(b)) => a == *b,
            (IdRef::Text(a), Id::Text(b)) => a == b,
            _ => false,
        }
    }
    pub(crate) fn own(self) -> Id {
        match self {
            IdRef::Number(n) => Id::Number(n),
            IdRef::Text(t) => Id::Text(t.to_owned()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Style {
    pub colour: Option<[u8; 3]>,
    pub size: f32,
    pub height: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self { colour: None, size: 1.0, height: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Label {
    at: [f32; 3],
    text: String,
    range: f32,
    style: Style,
}

/// What every resource asked to have drawn.
#[derive(Default)]
pub(crate) struct Labels {
    by_resource: BTreeMap<String, Vec<(Id, Label)>>,
    all: usize,
}

/// A label close enough to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Near {
    pub distance: f32,
    pub at: [f32; 3],
    pub text: String,
    pub range: f32,
    pub style: Style,
}

impl Labels {
    /// Puts `text` at `at` for `resource`'s label `id`, or does nothing at
    /// all where that label already has these values: no allocation, so a
    /// script can call it every frame. `range` is in metres, at most
    /// [`MAX_RANGE`].
    #[cfg(test)]
    pub(crate) fn set(&mut self, resource: &str, id: IdRef, at: [f32; 3], text: &str, range: f32) -> Result<(), String> {
        self.set_styled(resource, id, at, text, range, Style::default())
    }

    fn set_styled(
        &mut self,
        resource: &str,
        id: IdRef,
        at: [f32; 3],
        text: &str,
        range: f32,
        style: Style,
    ) -> Result<(), String> {
        if matches!(id, IdRef::Text(t) if t.is_empty() || t.len() > MAX_ID_BYTES) {
            return Err(format!(
                "label.set: a string id is 1 to {MAX_ID_BYTES} bytes"
            ));
        }
        if !at.iter().all(|c| c.is_finite() && c.abs() < REACH) {
            return Err("label.set: x, y and z are finite numbers below 100000".to_owned());
        }
        if !range.is_finite() || range <= 0.0 || range > MAX_RANGE {
            return Err("label.set: range is a number of metres above 0 and at most 50".to_owned());
        }
        if !(0.75..=1.5).contains(&style.size) || !(-10.0..=10.0).contains(&style.height) {
            return Err("label.set: size must be 0.75 to 1.5 and height -10 to 10 metres".to_owned());
        }
        if text.trim().is_empty() || text.chars().count() > MAX_CHARS {
            return Err(format!("label.set: text is 1 to {MAX_CHARS} characters"));
        }
        let mine = self.by_resource.get_mut(resource);
        if let Some(mine) = mine {
            if let Some((_, old)) = mine.iter_mut().find(|(i, _)| id.is(i)) {
                if old.at != at || old.range != range || old.text != text || old.style != style {
                    *old = Label {
                        at,
                        text: text.to_owned(),
                        range,
                        style,
                    };
                }
                return Ok(());
            }
            if mine.len() >= MAX_PER_RESOURCE {
                return Err(format!(
                    "label.set: at most {MAX_PER_RESOURCE} labels for a resource"
                ));
            }
        }
        if self.all >= MAX_ALL {
            return Err(format!("label.set: at most {MAX_ALL} labels in all"));
        }
        let label = Label {
            at,
            text: text.to_owned(),
            range,
            style,
        };
        match self.by_resource.get_mut(resource) {
            Some(mine) => mine.push((id.own(), label)),
            None => {
                self.by_resource
                    .insert(resource.to_owned(), vec![(id.own(), label)]);
            }
        }
        self.all += 1;
        Ok(())
    }

    /// Takes `resource`'s label `id` away. Whether there was one.
    pub(crate) fn clear(&mut self, resource: &str, id: IdRef) -> bool {
        let Some(mine) = self.by_resource.get_mut(resource) else {
            return false;
        };
        let Some(at) = mine.iter().position(|(i, _)| id.is(i)) else {
            return false;
        };
        mine.remove(at);
        self.all -= 1;
        if mine.is_empty() {
            self.by_resource.remove(resource);
        }
        true
    }

    /// Takes all of `resource`'s labels away.
    pub(crate) fn release(&mut self, resource: &str) {
        if let Some(mine) = self.by_resource.remove(resource) {
            self.all -= mine.len();
        }
    }

    pub(crate) fn release_all(&mut self) {
        self.by_resource.clear();
        self.all = 0;
    }

    pub(crate) fn len(&self) -> usize {
        self.all
    }

    pub(crate) fn count(&self, resource: &str) -> usize {
        self.by_resource.get(resource).map_or(0, Vec::len)
    }

    /// The labels within their range of `here`, nearest first, at most
    /// [`MAX_LOOKED`]. Two at one distance keep the order of their
    /// resource's name, then id.
    pub(crate) fn nearest(&self, here: [f32; 3]) -> Vec<Near> {
        let mut within: Vec<(f32, &str, &Id, &Label)> = Vec::new();
        for (resource, labels) in &self.by_resource {
            for (id, label) in labels {
                let distance = here
                    .iter()
                    .zip(label.at)
                    .map(|(a, b)| (a - b) * (a - b))
                    .sum::<f32>()
                    .sqrt();
                if distance <= label.range {
                    within.push((distance, resource, id, label));
                }
            }
        }
        within.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.cmp(b.1))
                .then_with(|| a.2.cmp(b.2))
        });
        // Offer each resource's nearest candidate before any resource's
        // second one. The game projection and rectangle work stay bounded.
        let mut counts = BTreeMap::<&str, usize>::new();
        let mut ranked: Vec<_> = within.into_iter().map(|(d, owner, _, l)| {
            let count = counts.entry(owner).or_default();
            let rank = *count;
            *count += 1;
            (rank, d, l)
        }).collect();
        ranked.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        ranked.into_iter().take(MAX_LOOKED)
            .map(|(_, distance, l)| Near {
                distance,
                at: l.at,
                text: l.text.clone(),
                range: l.range,
                style: l.style,
            })
            .collect()
    }
}

/// How big a label at `distance` is (1 near, smaller farther) and how
/// opaque (1, fading to 0 over the last quarter of its `range`).
pub(crate) fn look(distance: f32, range: f32) -> (f32, f32) {
    let scale = 1.0 - 0.28 * (distance / range).clamp(0.0, 1.0);
    let t = ((range - distance) / (range * 0.25)).clamp(0.0, 1.0);
    (scale, t * t * (3.0 - 2.0 * t))
}

static LABELS: Mutex<Labels> = Mutex::new(Labels {
    by_resource: BTreeMap::new(),
    all: 0,
});

fn held() -> std::sync::MutexGuard<'static, Labels> {
    LABELS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn set(
    resource: &str,
    id: IdRef,
    at: [f32; 3],
    text: &str,
    range: Option<f32>,
    style: Style,
) -> Result<(), String> {
    held().set_styled(resource, id, at, text, range.unwrap_or(DEFAULT_RANGE), style)
}

/// Takes the label away. Whether there was one.
pub(crate) fn clear(resource: &str, id: IdRef) -> bool {
    held().clear(resource, id)
}

/// A resource stopped, failed to start, or the player left: its labels go.
pub(crate) fn release(resource: &str) {
    held().release(resource);
}

pub(crate) fn release_all() {
    held().release_all();
}

/// Whether any resource has a label.
pub(crate) fn any() -> bool {
    held().len() > 0
}

pub(crate) fn nearest(here: [f32; 3]) -> Vec<Near> {
    held().nearest(here)
}

/// How many labels `resource` has now.
#[cfg(test)]
pub(crate) fn count(resource: &str) -> usize {
    held().count(resource)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> [f32; 3] {
        [x, 0.0, 0.0]
    }

    #[test]
    fn the_same_values_again_change_nothing() {
        let mut l = Labels::default();
        l.set("shop", IdRef::Text("door"), at(1.0), "Open", 10.0)
            .unwrap();
        let before = l.by_resource["shop"][0].1.text.as_ptr();
        for _ in 0..1000 {
            l.set("shop", IdRef::Text("door"), at(1.0), "Open", 10.0)
                .unwrap();
        }
        assert_eq!((l.len(), l.count("shop")), (1, 1));
        // Not even a new string was made.
        assert_eq!(l.by_resource["shop"][0].1.text.as_ptr(), before);
    }

    #[test]
    fn new_values_for_an_id_replace_it() {
        let mut l = Labels::default();
        l.set("shop", IdRef::Number(1), at(1.0), "Open", 10.0)
            .unwrap();
        l.set("shop", IdRef::Number(1), at(2.0), "Shut", 20.0)
            .unwrap();
        assert_eq!(l.len(), 1);
        let near = l.nearest(at(2.0));
        assert_eq!(near.len(), 1);
        assert_eq!((near[0].text.as_str(), near[0].range), ("Shut", 20.0));
    }

    #[test]
    fn two_resources_can_both_use_one_id() {
        let mut l = Labels::default();
        l.set("shop", IdRef::Text("door"), at(1.0), "Shop", 10.0)
            .unwrap();
        l.set("bank", IdRef::Text("door"), at(2.0), "Bank", 10.0)
            .unwrap();
        // A string and a number are different ids.
        l.set("bank", IdRef::Number(1), at(3.0), "One", 10.0)
            .unwrap();
        l.set("bank", IdRef::Text("1"), at(4.0), "Text one", 10.0)
            .unwrap();
        assert_eq!((l.len(), l.count("shop"), l.count("bank")), (4, 1, 3));
        assert!(l.clear("shop", IdRef::Text("door")));
        assert_eq!(l.count("bank"), 3);
        assert!(!l.clear("shop", IdRef::Text("door")));
    }

    #[test]
    fn a_resource_has_32_and_all_have_128() {
        let mut l = Labels::default();
        for i in 0..MAX_PER_RESOURCE as i64 {
            l.set("a", IdRef::Number(i), at(0.0), "x", 10.0).unwrap();
        }
        let e = l
            .set("a", IdRef::Number(99), at(0.0), "x", 10.0)
            .unwrap_err();
        assert!(e.contains("32"), "{e}");
        // The same id still changes, and room opens when one goes.
        l.set("a", IdRef::Number(0), at(5.0), "y", 10.0).unwrap();
        assert!(l.clear("a", IdRef::Number(0)));
        l.set("a", IdRef::Number(99), at(0.0), "x", 10.0).unwrap();
        for r in ["b", "c", "d"] {
            for i in 0..MAX_PER_RESOURCE as i64 {
                l.set(r, IdRef::Number(i), at(0.0), "x", 10.0).unwrap();
            }
        }
        assert_eq!(l.len(), MAX_ALL);
        let e = l
            .set("e", IdRef::Number(0), at(0.0), "x", 10.0)
            .unwrap_err();
        assert!(e.contains("128"), "{e}");
        assert_eq!(l.count("e"), 0);
        // Changing one that exists is no new label.
        l.set("b", IdRef::Number(3), at(9.0), "z", 10.0).unwrap();
        assert_eq!(l.len(), MAX_ALL);
    }

    #[test]
    fn a_refused_label_changes_nothing() {
        let mut l = Labels::default();
        l.set("a", IdRef::Number(1), at(1.0), "Keep", 10.0).unwrap();
        let long = "x".repeat(MAX_CHARS + 1);
        for (pos, text, range) in [
            ([f32::NAN, 0.0, 0.0], "t", 10.0),
            ([0.0, f32::INFINITY, 0.0], "t", 10.0),
            ([0.0, 0.0, 100_000.0], "t", 10.0),
            (at(1.0), "", 10.0),
            (at(1.0), "   ", 10.0),
            (at(1.0), long.as_str(), 10.0),
            (at(1.0), "t", 0.0),
            (at(1.0), "t", -3.0),
            (at(1.0), "t", f32::NAN),
        ] {
            assert!(l.set("a", IdRef::Number(1), pos, text, range).is_err());
            assert!(l.set("a", IdRef::Number(2), pos, text, range).is_err());
        }
        assert_eq!(l.len(), 1);
        assert_eq!(l.nearest(at(1.0))[0].text, "Keep");
        // A string id is not empty and not long.
        for id in ["", &"i".repeat(MAX_ID_BYTES + 1)] {
            assert!(l.set("a", IdRef::Text(id), at(1.0), "t", 10.0).is_err());
        }
        l.set(
            "a",
            IdRef::Text(&"i".repeat(MAX_ID_BYTES)),
            at(1.0),
            "t",
            10.0,
        )
        .unwrap();
        l.release("a");
        l.set("a", IdRef::Number(1), at(1.0), "Keep", 10.0).unwrap();
        // The longest is fine, counted in characters not bytes.
        let edge = "é".repeat(MAX_CHARS);
        l.set("a", IdRef::Number(2), at(1.0), &edge, 10.0).unwrap();
    }

    #[test]
    fn a_range_over_50_metres_is_refused_without_replacing_the_label() {
        let mut l = Labels::default();
        l.set("a", IdRef::Number(1), at(0.0), "Far", 50.0).unwrap();
        assert!(l.set("a", IdRef::Number(1), at(0.0), "Wrong", 50.1).is_err());
        assert_eq!(l.nearest(at(49.0)).len(), 1);
        assert_eq!(l.nearest(at(51.0)).len(), 0);
        assert_eq!(l.nearest(at(49.0))[0].range, MAX_RANGE);
        assert_eq!(l.nearest(at(49.0))[0].text, "Far");
        assert_eq!(l.len(), 1);
    }

    #[test]
    fn a_near_resource_does_not_take_all_candidates() {
        let mut l = Labels::default();
        for n in 0..MAX_PER_RESOURCE as i64 {
            l.set("a", IdRef::Number(n), at(1.0), "Busy", 50.0).unwrap();
        }
        let style = Style { colour: Some([0, 128, 255]), size: 1.5, height: 1.0 };
        l.set_styled("b", IdRef::Number(0), at(10.0), "Other", 50.0, style).unwrap();
        let offered = l.nearest(at(0.0));
        assert_eq!(offered[1].text, "Other");
        assert_eq!(offered[1].style, style);
        assert_eq!(offered.len(), MAX_LOOKED);
    }

    #[test]
    fn the_range_with_none_given_is_10_metres() {
        let mut l = Labels::default();
        l.set("a", IdRef::Number(1), at(0.0), "Near", DEFAULT_RANGE)
            .unwrap();
        assert_eq!(l.nearest(at(10.0)).len(), 1);
        assert_eq!(l.nearest(at(10.5)).len(), 0);
        assert_eq!(DEFAULT_RANGE, 10.0);
    }

    #[test]
    fn the_nearest_come_first_and_only_those_in_range() {
        let mut l = Labels::default();
        for (i, x) in [8.0, 2.0, 40.0, 5.0].into_iter().enumerate() {
            l.set("a", IdRef::Number(i as i64), at(x), "t", 10.0)
                .unwrap();
        }
        let d: Vec<f32> = l.nearest(at(0.0)).iter().map(|n| n.distance).collect();
        assert_eq!(d, [2.0, 5.0, 8.0]);
    }

    #[test]
    fn an_even_tie_is_broken_by_resource_then_id() {
        let mut l = Labels::default();
        l.set("b", IdRef::Number(1), at(3.0), "b1", 10.0).unwrap();
        l.set("a", IdRef::Text("z"), at(-3.0), "az", 10.0).unwrap();
        l.set("a", IdRef::Number(2), at(3.0), "a2", 10.0).unwrap();
        let t: Vec<String> = l.nearest(at(0.0)).into_iter().map(|n| n.text).collect();
        assert_eq!(t, ["a2", "b1", "az"]);
    }

    #[test]
    fn few_are_looked_at_when_many_are_near() {
        let mut l = Labels::default();
        for r in ["a", "b", "c", "d"] {
            for i in 0..MAX_PER_RESOURCE as i64 {
                l.set(r, IdRef::Number(i), at(i as f32 * 0.1), "t", 10.0)
                    .unwrap();
            }
        }
        let near = l.nearest(at(0.0));
        assert_eq!(near.len(), MAX_LOOKED);
        assert!(near.windows(2).all(|w| w[0].distance <= w[1].distance));
    }

    #[test]
    fn a_resources_labels_go_and_the_others_stay() {
        let mut l = Labels::default();
        for r in ["a", "b"] {
            l.set(r, IdRef::Number(1), at(1.0), "t", 10.0).unwrap();
            l.set(r, IdRef::Number(2), at(2.0), "t", 10.0).unwrap();
        }
        l.release("a");
        assert_eq!((l.len(), l.count("a"), l.count("b")), (2, 0, 2));
        l.release("a");
        l.release("never");
        assert_eq!(l.len(), 2);
        // The room it held is free again.
        for i in 0..MAX_PER_RESOURCE as i64 {
            l.set("a", IdRef::Number(i), at(1.0), "t", 10.0).unwrap();
        }
        l.release_all();
        assert_eq!(l.len(), 0);
        assert!(l.nearest(at(1.0)).is_empty());
    }

    #[test]
    fn a_label_fades_over_the_last_quarter_of_its_range() {
        let (near_scale, near_opacity) = look(0.0, 10.0);
        assert_eq!((near_scale, near_opacity), (1.0, 1.0));
        assert_eq!(look(7.5, 10.0).1, 1.0);
        let (scale, opacity) = look(9.0, 10.0);
        assert!(opacity > 0.0 && opacity < 1.0 && scale < 1.0 && scale > 0.7);
        assert_eq!(look(10.0, 10.0).1, 0.0);
        // Any range is fine, a small one too.
        assert_eq!(look(0.5, 1.0).1, 1.0);
    }
}
