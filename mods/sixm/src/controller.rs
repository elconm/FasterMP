//! Focused FasterMP controller navigation; no synthetic OS input.
use larp_mod_api::{Mod, RawPad, pad};
use std::time::{Duration, Instant};

pub fn foreground() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId,
        };
        let hwnd = GetAncestor(GetForegroundWindow(), GA_ROOT);
        let mut pid = 0;
        if !hwnd.is_null() {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        pid == std::process::id()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn pressed(m: &Mod, name: &str) -> bool {
    let button = match name {
        "a" => pad::A,
        "b" => pad::B,
        "x" => pad::X,
        "y" => pad::Y,
        "up" | "rb+up" => pad::UP,
        "down" | "rb+down" => pad::DOWN,
        "left" | "lb+left" => pad::LEFT,
        "right" | "lb+right" => pad::RIGHT,
        "lb" => pad::LEFT_SHOULDER,
        "rb" => pad::RIGHT_SHOULDER,
        _ => return false,
    };
    let modifier = match name {
        "lb+left" | "lb+right" => pad::LEFT_SHOULDER,
        "rb+up" | "rb+down" => pad::RIGHT_SHOULDER,
        _ => 0,
    };
    foreground() && crate::pad_source::pressed(m, button)
        && (modifier == 0 || crate::pad_source::sample(m).is_some_and(|p| p.buttons & modifier == modifier))
}

const NAV_BITS: [u32; 10] = [
    pad::UP,
    pad::DOWN,
    pad::LEFT,
    pad::RIGHT,
    pad::A,
    pad::B,
    pad::X,
    pad::Y,
    0,
    0,
];
const NAV_ACTIONS: [&str; 10] = [
    "up",
    "down",
    "left",
    "right",
    "accept",
    "back",
    "secondary",
    "tertiary",
    "page_up",
    "page_down",
];

pub fn stick_bits(p: RawPad, threshold: f32) -> u32 {
    if p.left_x.abs() > p.left_y.abs() && p.left_x.abs() >= threshold {
        if p.left_x > 0.0 {
            pad::RIGHT
        } else {
            pad::LEFT
        }
    } else if p.left_y.abs() >= threshold {
        if p.left_y > 0.0 { pad::UP } else { pad::DOWN }
    } else {
        0
    }
}

#[derive(Default)]
pub struct Navigation {
    owner: Option<u64>,
    held: u32,
    raw_previous: u32,
    stick: u32,
    repeat: Option<(u32, Instant)>,
    blocked: u32,
    /// LB and RB down when this focus began: their taps are not this page's.
    stale: u32,
    /// The menu controls held and just pressed on a wheel or joystick
    /// (`keys::wheel_nav`), for the next tick; set when some are bound.
    pub wheel: Option<(u32, u32)>,
}

const SHOULDERS: u32 = pad::LEFT_SHOULDER | pad::RIGHT_SHOULDER;

impl Navigation {
    #[cfg(test)]
    pub fn tick(
        &mut self,
        owner: Option<u64>,
        raw: Option<RawPad>,
        now: Instant,
    ) -> Option<&'static str> {
        self.tick_with(owner, raw, now, NAV_BITS)
    }

    #[cfg(test)]
    pub fn tick_with(
        &mut self,
        owner: Option<u64>,
        raw: Option<RawPad>,
        now: Instant,
        mapping: [u32; 10],
    ) -> Option<&'static str> {
        self.tick_sample(owner, raw, now, mapping, 0, 0)
    }

    pub fn tick_sample(
        &mut self,
        owner: Option<u64>,
        raw: Option<RawPad>,
        now: Instant,
        mapping: [u32; 10],
        pressed: u32,
        taps: u32,
    ) -> Option<&'static str> {
        let wheel = self.wheel.take();
        // A wheel without a pad still moves through the menus.
        let raw = raw
            .filter(|p| p.connected != 0)
            .or_else(|| wheel.map(|_| RawPad { connected: 1, ..RawPad::default() }));
        let Some(raw) = raw.filter(|_| owner.is_some()) else {
            *self = Self::default();
            return None;
        };
        let stick = stick_bits(raw, if self.stick == 0 { 0.60 } else { 0.40 });
        self.stick = stick;
        let physical = raw.buttons | stick;
        if self.owner != owner {
            self.owner = owner;
            self.held = 0;
            self.raw_previous = physical;
            self.repeat = None;
            self.blocked = physical;
            self.stale = physical & SHOULDERS;
            return None;
        }
        let stale = self.stale;
        self.stale &= physical;
        self.blocked &= physical;
        let edges = physical & !self.raw_previous;
        self.raw_previous = physical;
        let mut held = 0u32;
        let mut new = 0u32;
        let (wheel_held, wheel_new) = wheel.unwrap_or_default();
        for (i, b) in mapping.into_iter().enumerate() {
            if wheel_new & (1 << i) != 0 {
                new |= 1 << i;
            }
            if wheel_held & (1 << i) != 0 {
                held |= 1 << i;
            }
            // LB or RB alone (pages), which are also the shortcuts'
            // modifiers: on a tap (`taps`, as `pad_source` tells them), as in
            // `keys::pad_pressed`, so holding one or starting a shortcut does
            // not turn a page.
            if b != 0 && b & !SHOULDERS == 0 {
                if taps & b != 0 && stale & b == 0 {
                    new |= 1 << i;
                }
                continue;
            }
            let primary = crate::keys::pad_primary(b);
            let fixed_stick = i < 4 && stick == NAV_BITS[i];
            let active = (fixed_stick || crate::keys::pad_matches(raw.buttons, b))
                && self.blocked & (if fixed_stick { NAV_BITS[i] } else { primary }) == 0;
            // The host can observe an entire tap between mod ticks. Preserve
            // its edge, but don't infer a released modifier from unrelated edges.
            if primary != 0 && pressed & primary != 0
                && self.blocked & primary == 0
                && crate::keys::pad_matches(raw.buttons | primary, b)
            {
                new |= 1 << i;
            }
            if active {
                let bit = 1 << i;
                held |= bit;
                // Releasing a shoulder while the D-pad is still held cannot
                // turn the opening chord into a navigation press.
                if self.held & bit == 0
                    && (edges & (if fixed_stick { NAV_BITS[i] } else { primary })) != 0
                {
                    new |= bit;
                }
            }
        }
        self.held = held;
        // A direction may also have been pressed and released between frames.
        let tap_direction = (new & !held & 0b1111).trailing_zeros();
        let direction = (held & 0b1111).trailing_zeros();
        let mut step = None;
        if direction < 4 {
            let bit = 1 << direction;
            if new & bit != 0 {
                self.repeat = Some((bit, now + Duration::from_millis(350)));
                step = Some(NAV_ACTIONS[direction as usize]);
            } else if self.repeat.is_some_and(|(b, t)| b == bit && now >= t) {
                self.repeat = Some((bit, now + Duration::from_millis(105)));
                step = Some(NAV_ACTIONS[direction as usize]);
            }
        } else {
            self.repeat = None;
        }
        [5usize, 4, 6, 7, 8, 9]
            .into_iter()
            .find(|i| new & (1 << i) != 0)
            .map(|i| NAV_ACTIONS[i])
            .or(step)
            .or_else(|| NAV_ACTIONS.get(tap_direction as usize).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(buttons: u32) -> Option<RawPad> {
        Some(RawPad {
            connected: 1,
            buttons,
            ..RawPad::default()
        })
    }
    #[test]
    fn supervisor_latched_face_taps_survive_release_without_repeat_or_clickthrough() {
        let mut nav = Navigation::default();
        let now = Instant::now();
        for (owner, pressed, expected) in [
            (1, pad::A, None),
            (1, pad::A, Some("accept")),
            (1, 0, None),
            (1, pad::B, Some("back")),
            (2, pad::B, None),
            (2, 0, None),
        ] {
            assert_eq!(nav.tick_sample(Some(owner), p(0), now, NAV_BITS, pressed, 0), expected);
        }
    }

    #[test]
    fn gameinput_direction_bits_match_menu_actions_for_holds_and_short_taps() {
        let t = Instant::now();
        // Literal masks from the host ABI, not derived from the menu bindings.
        for (bit, action) in [(0x40, "up"), (0x80, "down"), (0x100, "left"), (0x200, "right")] {
            let mut nav = Navigation::default();
            assert_eq!(nav.tick(Some(1), p(0), t), None);
            assert_eq!(nav.tick(Some(1), p(bit), t), Some(action));
            assert_eq!(nav.tick(Some(1), p(0), t), None);
            assert_eq!(nav.tick_sample(Some(1), p(0), t, NAV_BITS, bit, 0), Some(action));
        }
    }

    #[test]
    fn focus_changes_never_click_held_buttons() {
        let mut nav = Navigation::default();
        let t = Instant::now();
        assert_eq!(nav.tick(Some(1), p(pad::A), t), None);
        assert_eq!(nav.tick(Some(1), p(pad::A), t), None);
        nav.tick(Some(1), p(0), t);
        assert_eq!(nav.tick(Some(1), p(pad::A), t), Some("accept"));
        assert_eq!(nav.tick(Some(2), p(pad::A), t), None);
        assert_eq!(nav.tick(None, p(pad::B), t), None);
        assert_eq!(nav.tick(Some(2), p(pad::B), t), None);
    }
    #[test]
    fn navigation_repeats_but_accept_does_not() {
        let mut nav = Navigation::default();
        let t = Instant::now();
        nav.tick(Some(1), p(0), t);
        assert_eq!(nav.tick(Some(1), p(pad::DOWN), t), Some("down"));
        assert_eq!(
            nav.tick(Some(1), p(pad::DOWN), t + Duration::from_millis(200)),
            None
        );
        assert_eq!(
            nav.tick(Some(1), p(pad::DOWN), t + Duration::from_millis(350)),
            Some("down")
        );
        assert_eq!(nav.tick(Some(1), p(pad::A), t), Some("accept"));
        assert_eq!(
            nav.tick(Some(1), p(pad::A), t + Duration::from_secs(1)),
            None
        );
    }
    #[test]
    fn shoulder_pages_turn_on_a_tap_and_never_for_a_shortcut() {
        use crate::pad_source::Taps;
        let mut map = NAV_BITS;
        map[8] = pad::LEFT_SHOULDER;
        map[9] = pad::RIGHT_SHOULDER;
        let t0 = Instant::now();
        let (mut nav, mut taps) = (Navigation::default(), Taps::default());
        let rb = pad::RIGHT_SHOULDER;
        // Each tick: the pad as held, its taps as `pad_source` would see them.
        let mut tick = |buttons: u32, ms: u64| {
            let now = t0 + Duration::from_millis(ms);
            let tapped = taps.step(buttons, now, ms == 0);
            nav.tick_sample(Some(1), p(buttons), now, map, 0, tapped)
        };
        assert_eq!(tick(0, 0), None);
        assert_eq!(tick(0, 10), None);
        // A press alone does nothing yet; letting go soon is a tap.
        assert_eq!(tick(rb, 20), None);
        assert_eq!(tick(0, 100), Some("page_down"));
        assert_eq!(tick(pad::LEFT_SHOULDER, 200), None);
        assert_eq!(tick(0, 260), Some("page_up"));
        // Starting a shortcut: R1, then Up, let go together.
        assert_eq!(tick(rb, 300), None);
        assert_eq!(tick(rb | pad::UP, 340), None);
        assert_eq!(tick(0, 380), None);
        // Held, and let go late.
        assert_eq!(tick(rb, 400), None);
        assert_eq!(tick(rb, 800), None);
        assert_eq!(tick(0, 1200), None);
    }
    #[test]
    fn a_shoulder_held_when_the_page_opened_does_not_turn_it() {
        let mut map = NAV_BITS;
        map[9] = pad::RIGHT_SHOULDER;
        let t = Instant::now();
        let mut nav = Navigation::default();
        let rb = pad::RIGHT_SHOULDER;
        assert_eq!(nav.tick_sample(Some(1), p(rb), t, map, 0, 0), None);
        // Let go, and told as a tap: down since before this page.
        assert_eq!(nav.tick_sample(Some(1), p(0), t, map, 0, rb), None);
        // A later tap turns it.
        assert_eq!(nav.tick_sample(Some(1), p(0), t, map, 0, rb), Some("page_down"));
    }
    #[test]
    fn stick_deadzone_and_chords() {
        let mut nav = Navigation::default();
        let t = Instant::now();
        nav.tick(Some(1), p(0), t);
        let mut raw = p(0).unwrap();
        raw.left_x = 0.25;
        assert_eq!(nav.tick(Some(1), Some(raw), t), None);
        raw.left_x = 0.8;
        assert_eq!(nav.tick(Some(1), Some(raw), t), Some("right"));
        assert_eq!(nav.tick(Some(1), p(pad::UP | pad::RIGHT_SHOULDER), t), None);
        assert_eq!(nav.tick(Some(1), p(pad::UP), t), None);
        assert_eq!(
            nav.tick(Some(1), p(pad::DOWN | pad::RIGHT_SHOULDER), t),
            None
        );
        assert_eq!(nav.tick(Some(1), p(pad::DOWN), t), None);
    }
}
