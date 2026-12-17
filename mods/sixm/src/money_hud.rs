//! Empty-world HUD visibility for the supported title.
//! The cash, bank, stamina and focus layouts follow neocromicon's
//! KeepMyHUD v1.0.1 (https://github.com/neocromicon/KeepMyHUD), MIT.
//! See KEEPMYHUD-LICENSE for its notice.
use larp_mod_api::Mod;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const DISPATCH: usize = 0x4dda160;
const ENTRY: [u8; 32] = [
    0x48, 0x8b, 0x01, 0x4c, 0x8d, 0x05, 0x36, 0, 0, 0, 0x48, 0x8b, 0x40, 0x38, 0x4c, 0x39, 0xc0,
    0x0f, 0x84, 0x29, 0, 0, 0, 0x4c, 0x8d, 0x05, 0x12, 1, 0, 0, 0x4c, 0x39,
];
const STOLEN: usize = 17;
const OR_VTABLE: usize = 0x61b0e60;
const HUD_MANAGER: usize = 0x78aeed0;

static HOOK: OnceLock<Option<(usize, &'static [AtomicUsize; 6])>> = OnceLock::new();

fn read<const N: usize>(at: usize) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    crate::pool::copy(at, &mut bytes).then_some(bytes)
}

fn ptr(at: usize) -> Option<usize> {
    let pointer = usize::from_le_bytes(read(at)?);
    (pointer > 0x10000).then_some(pointer)
}

fn predicate(
    base: usize,
    manager: usize,
    slot: u32,
    count: u16,
    show: usize,
    children: u16,
) -> Option<usize> {
    let node = ptr(manager + 0x20 + slot as usize * 8)?;
    if u32::from_le_bytes(read(node + 8)?) != 8
        || u32::from_le_bytes(read(node + 0xc)?) != slot
        || u16::from_le_bytes(read(node + 0x18)?) != count
    {
        return None;
    }
    let rule = ptr(ptr(node + 0x10)? + show * 8)?;
    let predicate = ptr(rule + 8)?;
    (u32::from_le_bytes(read(rule)?) == 4
        && ptr(predicate)? == base + OR_VTABLE
        && u16::from_le_bytes(read(predicate + 0x10)?) == children)
        .then_some(predicate)
}

const MAP_VTABLE: usize = 0x61a71e0;

fn map_show(base: usize, manager: usize, slot: u32, count: u16) -> Option<usize> {
    let node = ptr(manager + 0x20 + slot as usize * 8)?;
    if u32::from_le_bytes(read(node + 8)?) != 2
        || u32::from_le_bytes(read(node + 12)?) != slot
        || u16::from_le_bytes(read(node + 24)?) != count
    {
        return None;
    }
    let rules = ptr(node + 16)?;
    let rule = ptr(rules + (count as usize - 1) * 8)?;
    let show = ptr(rule + 8)?;
    (u32::from_le_bytes(read(rule)?) == 1 && ptr(show)? == base + MAP_VTABLE).then_some(show)
}

fn stub(base: usize, slots: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x8b, 0x01]; // mov rax, [rcx]
    for (index, table) in [OR_VTABLE, MAP_VTABLE, OR_VTABLE].into_iter().enumerate() {
        code.extend([0x49, 0xb8]);
        code.extend((base + table).to_le_bytes());
        code.extend([0x4c, 0x39, 0xc0, 0x75, 24]); // skip this pair on vtable mismatch
        code.extend([0x49, 0xb8]);
        code.extend((slots + index * 16).to_le_bytes());
        code.extend([0x49, 0x3b, 0x08, 0x74, 6]); // first pointer matches
        code.extend([0x49, 0x3b, 0x48, 8, 0x75, 3]); // skip hide on second mismatch
        code.extend([0x31, 0xc0, 0xc3]); // return false
    }

    // Reproduce the stolen instructions, relocating the RIP-relative LEA.
    code.extend([0x49, 0xb8]); // original: mov r8, original LEA target
    code.extend((base + DISPATCH + 10 + 0x36).to_le_bytes());
    code.extend(&ENTRY[10..STOLEN]);
    code.extend(crate::crashfix::jump(base + DISPATCH + STOLEN));
    code
}

/// Reuse an earlier DLL's live state only when the whole guard is ours.
fn previous_state<T>(
    at: usize,
    state_offset: usize,
    build: impl FnOnce(usize) -> Vec<u8>,
) -> Option<&'static T> {
    let jump = read::<14>(at)?;
    if jump[..6] != crate::crashfix::jump(0)[..6] {
        return None;
    }
    let entry = usize::from_le_bytes(jump[6..].try_into().ok()?);
    let state = ptr(entry.checked_add(state_offset)?)?;
    let code = build(state);
    let mut installed = vec![0; code.len()];
    if !state.is_multiple_of(std::mem::align_of::<T>())
        || !crate::pool::copy(entry, &mut installed)
        || installed != code
        || !crate::pool::readable(state, std::mem::size_of::<T>())
    {
        return None;
    }
    // SAFETY: our exact guard points to AtomicUsize storage leaked at installation.
    Some(unsafe { &*(state as *const T) })
}

fn install(m: &Mod) -> Option<(usize, &'static [AtomicUsize; 6])> {
    let base = crate::pool::title()?;
    let at = base + DISPATCH;
    // First predicate pair begins with an immediate pointer to slots[0].
    if let Some(slots) = previous_state(at, 20, |slots| stub(base, slots)) {
        return Some((base, slots));
    }
    if read::<32>(at)? != ENTRY {
        m.log("empty world: money HUD dispatch does not match this title build");
        return None;
    }
    // Process-lifetime storage, like the title guard that reads it.
    let slots = Box::leak(Box::new([const { AtomicUsize::new(0) }; 6]));
    let code = stub(base, slots.as_ptr() as usize);
    let status = crate::crashfix::install("money HUD", at, &ENTRY[..STOLEN], STOLEN, &code);
    m.log(&format!("empty world: money HUD: {status}"));
    (status == "the guard is in").then_some((base, slots))
}

/// The parts of an empty world this HUD hides; all off outside one.
#[derive(Clone, Copy, Default)]
pub(crate) struct Parts {
    /// The game's cash and bank (BuckMe) on the HUD and the map.
    pub cash: bool,
    /// The map's story tabs.
    pub tabs: bool,
    /// Selected story notification feeds.
    pub feeds: bool,
    /// The focus bar, with focus off.
    pub focus: bool,
    /// The stamina bar, when nothing drains stamina.
    pub unlimited: bool,
}

pub(crate) fn update(m: &Mod, parts: Parts) {
    // On every server: the hook that also sees the game's HUD come and go.
    story_widgets::watch(m);
    if !(parts.cash || parts.tabs || parts.feeds || parts.focus || parts.unlimited) {
        clear();
        return;
    }
    story_widgets::update(m, parts.tabs, parts.feeds);
    if !(parts.cash || parts.focus || parts.unlimited) {
        if let Some(Some((_, slots))) = HOOK.get() {
            slots.iter().for_each(|slot| slot.store(0, Ordering::Release));
        }
        return;
    }
    let Some((base, slots)) = *HOOK.get_or_init(|| install(m)) else {
        return;
    };
    let manager = ptr(base + HUD_MANAGER);
    let cash_manager = manager.filter(|_| parts.cash);
    // KeepMyHUD v1.0.1's cash and bank node layouts on this title build.
    let cash = cash_manager.and_then(|manager| predicate(base, manager, 5, 1, 0, 14));
    let bank = cash_manager.and_then(|manager| predicate(base, manager, 7, 2, 1, 13));
    slots[0].store(cash.unwrap_or(0), Ordering::Release);
    slots[1].store(bank.unwrap_or(0), Ordering::Release);
    let map_cash = cash_manager.and_then(|manager| map_show(base, manager, 120, 1));
    let map_bank = cash_manager.and_then(|manager| map_show(base, manager, 121, 2));
    slots[2].store(map_cash.unwrap_or(0), Ordering::Release);
    slots[3].store(map_bank.unwrap_or(0), Ordering::Release);
    let stamina = manager
        .filter(|_| parts.unlimited)
        .and_then(|mgr| predicate(base, mgr, 63, 3, 2, 11));
    let focus = manager
        .filter(|_| parts.focus)
        .and_then(|mgr| predicate(base, mgr, 60, 3, 2, 9));
    slots[4].store(stamina.unwrap_or(0), Ordering::Release);
    slots[5].store(focus.unwrap_or(0), Ordering::Release);
}

/// Whether the game's own HUD shows: the one its D-pad down (or the key a
/// keyboard runner sends as it) toggles, and that hides itself about 11 s
/// later. `None` where it can't be read: the hook is not in on this title
/// build, or the game has not made that HUD yet since FasterMP loaded.
pub(crate) fn hud_visible() -> Option<bool> {
    story_widgets::hud_visible()
}

pub(crate) fn clear() {
    story_widgets::clear();
    if let Some(Some((_, slots))) = HOOK.get() {
        for slot in *slots {
            slot.store(0, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_branches_to_hide_or_the_relocated_dispatch() {
        let base = 0x1234_0000;
        let code = stub(base, 0x4567_0000);
        let target = |at: usize| at + 2 + code[at + 1] as usize;
        for offset in [0, 39, 78] {
            let hide = target(offset + 31);
            assert_eq!(&code[hide..hide + 3], &[0x31, 0xc0, 0xc3]);
            assert_eq!(target(offset + 16), hide + 3);
            assert_eq!(target(offset + 37), hide + 3);
        }
        let original = target(78 + 16);
        assert_eq!(
            &code[original + 2..original + 10],
            &(base + DISPATCH + 0x40).to_le_bytes()
        );
        assert_eq!(&code[original + 10..original + 17], &ENTRY[10..STOLEN]);
        assert_eq!(
            &code[original + 17..],
            &crate::crashfix::jump(base + DISPATCH + STOLEN)
        );
    }
}

// Filter the map's tab items as the UI propagates effective visibility.
// Never edit the tab list or change its indices (Map is index 1).
mod story_widgets {
    use super::*;

    const SHOW: usize = 0x66a2e0;
    const PROLOGUE: [u8; 14] = [
        0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0xba, 1, 0, 0, 0, 0x48, 0x89, 0xce,
    ];
    const TAB_VTABLE: usize = 0x6314590;
    const MAP: u32 = 0x8646b488;
    // PRE_Tab_Characters, PRE_Tab_Brief, PRE_Tab_Progress
    const STORY: [u32; 3] = [0xd2a7c3ca, 0xa31aca91, 0xe3d2ac98];
    // Case-sensitive widget names from the title's HUD layouts.
    const FEEDS: &[u32] = &[
        0xc600e536, // GRD_Notification_Feed_Simple
        0xe13eea0d, // PRE_NotificationBar
        0x8283fafc, // PAN_Notification_Bar
        0xb5bae680, // SP_Notification_Prompts
        0x09f2acea, // STACK_ToastFeed
        0xf16ea512, // PAN_HelpFeedChannel
        0x4131888e, // PAN_MissionNameFeed
        0x56e09b8f, // PAN_CentralFeedChannel
        0xca87a4ac, // PRE_CinematicTickerFeed
        0x32b03e86, // PRE_DefaultTickerFeed
        0x212bf62d, // SP_TickerFeedChannel
    ];
    // The widget the game's HUD toggle shows and hides: on while its byte at
    // 0x155 is 1, fading by its opacity at 0x157 (0 to 100). The byte goes to
    // 0 only once a fade out has ended; a fast second press can even fade it
    // out and in again with the byte left at 1. So it counts as going from
    // the moment its opacity falls, and as coming while it rises.
    const HUD: u32 = 0x0359e1e9;
    const HUD_ON: usize = 0x155;
    const OPACITY: usize = 0x157;
    const NAME: usize = 0x134;
    /// [filter: bit 0 the story tabs hidden, bit 5 ([`FEEDS_ON`]) the story
    /// feeds hidden, bits 1-4 what was suppressed; the last widget named
    /// `HUD` that the game showed].
    static STATE: OnceLock<Option<&'static [AtomicUsize; 2]>> = OnceLock::new();
    const TABS_ON: usize = 1;
    const FEEDS_ON: usize = 32;

    fn stub(base: usize, state: usize) -> Vec<u8> {
        // RAX and RDX are overwritten by the original function.
        let mut code = vec![0x48, 0xba]; // mov rdx, state
        code.extend(state.to_le_bytes());
        // On every server: the HUD widget is remembered where the game shows it.
        code.extend([0x81, 0xb9, 0x34, 1, 0, 0]); // cmp dword [rcx+0x134], HUD
        code.extend(HUD.to_le_bytes());
        code.extend([0x75, 4]); // jne past the store
        code.extend([0x48, 0x89, 0x4a, 8]); // mov [rdx+8], rcx
        // The feeds only while an empty world hides them.
        code.extend([0x48, 0xf7, 0x02, FEEDS_ON as u8, 0, 0, 0, 0x0f, 0x84]); // test [rdx]; jz tabs
        let no_feeds = code.len();
        code.extend([0; 4]);
        // Compare only the native widget name. FasterMP NUI has a separate renderer.
        code.extend([0x8b, 0x81, 0x34, 1, 0, 0]);
        for name in FEEDS {
            code.push(0x3d);
            code.extend(name.to_le_bytes());
            code.extend([0x75, 8, 0xf0, 0x48, 0x83, 0x0a, 16, 0x31, 0xc0, 0xc3]);
        }
        let tabs = code.len();
        code[no_feeds..no_feeds + 4].copy_from_slice(&((tabs - no_feeds - 4) as i32).to_le_bytes());
        // The story tabs only while an empty world hides them.
        code.extend([0x48, 0xf7, 0x02, TABS_ON as u8, 0, 0, 0, 0x0f, 0x84]); // test [rdx]; jz original
        let inactive = code.len();
        code.extend([0; 4]);
        code.extend([0x48, 0xb8]);
        code.extend((base + TAB_VTABLE).to_le_bytes());
        code.extend([0x48, 0x39, 0x01, 0x75, 0]);
        let other_class = code.len() - 1;
        code.extend([0x81, 0xb9, 0x80, 0, 0, 0]);
        code.extend(MAP.to_le_bytes());
        code.extend([0x75, 0]);
        let other_app = code.len() - 1;
        code.extend([0x8b, 0x81, 0x34, 1, 0, 0]); // widget name
        for (index, name) in STORY.into_iter().enumerate() {
            code.push(0x3d);
            code.extend(name.to_le_bytes());
            code.extend([0x75, 8]); // skip this item's bit and return
            code.extend([0xf0, 0x48, 0x83, 0x0a, 2 << index]); // lock or [rdx], bit
            code.extend([0x31, 0xc0, 0xc3]);
        }
        let original = code.len();
        code[inactive..inactive + 4]
            .copy_from_slice(&((original - inactive - 4) as i32).to_le_bytes());
        for branch in [other_class, other_app] {
            code[branch] = i8::try_from(original - branch - 1).unwrap() as u8;
        }
        code.extend(PROLOGUE);
        code.extend(crate::crashfix::jump(base + SHOW + PROLOGUE.len()));
        code
    }

    fn install(m: &Mod) -> Option<&'static [AtomicUsize; 2]> {
        let base = crate::pool::title()?;
        // The stub begins with mov rdx, state.
        if let Some(state) = previous_state(base + SHOW, 2, |state| stub(base, state)) {
            return Some(state);
        }
        if !crate::pool::matches_code(SHOW + PROLOGUE.len(), &[0xc6, 0x81, 0x55, 1, 0, 0, 1]) {
            m.log("empty world: map tab visibility layout mismatch");
            return None;
        }
        let state = Box::leak(Box::new([const { AtomicUsize::new(0) }; 2]));
        let code = stub(base, state.as_ptr() as usize);
        let status =
            crate::crashfix::install("map tabs", base + SHOW, &PROLOGUE, PROLOGUE.len(), &code);
        m.log(&format!("empty world: map tabs: {status}"));
        (status == "the guard is in").then_some(state)
    }

    /// The hook in, on every server, as soon as the title is there.
    pub(super) fn watch(m: &Mod) {
        STATE.get_or_init(|| install(m));
    }

    pub(super) fn hud_visible() -> Option<bool> {
        let state = (*STATE.get()?)?;
        let widget = state[1].load(Ordering::Acquire);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let (on, opacity) = read_widget(widget)?;
        let before = last.filter(|l| l.0 == widget).map(|l| (l.1, l.2));
        let visible = follow(before, on, opacity);
        *last = Some((widget, opacity, visible));
        Some(visible)
    }

    /// The widget, its opacity and what was said of it at the last read.
    static LAST: std::sync::Mutex<Option<(usize, u8, bool)>> = std::sync::Mutex::new(None);

    /// The HUD widget's on byte and opacity, when `widget` is still the one
    /// named `HUD` (the game may have made it again elsewhere since).
    pub(super) fn read_widget(widget: usize) -> Option<(bool, u8)> {
        if widget == 0 || u32::from_le_bytes(read(widget + NAME)?) != HUD {
            return None;
        }
        let b = read::<3>(widget + HUD_ON)?;
        Some((b[0] != 0, b[OPACITY - HUD_ON]))
    }

    /// Whether the HUD shows, from its on byte and opacity and the last read
    /// of the same widget (`(opacity, said)`): off, or fading out, is hidden;
    /// fading in is shown; a steady opacity keeps what was said.
    pub(super) fn follow(before: Option<(u8, bool)>, on: bool, opacity: u8) -> bool {
        match before {
            _ if !on => false,
            None => true,
            Some((was, _)) if opacity > was => true,
            Some((was, _)) if opacity < was => false,
            Some((_, said)) => said,
        }
    }

    pub(super) fn update(m: &Mod, tabs: bool, feeds: bool) {
        let on = if tabs { TABS_ON } else { 0 } | if feeds { FEEDS_ON } else { 0 };
        if on == 0 {
            clear();
            return;
        }
        if let Some(state) = STATE.get_or_init(|| install(m)) {
            let state = &state[0];
            let previous = state
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| Some(v & !(TABS_ON | FEEDS_ON) | on))
                .unwrap_or_default();
            static REPORTED: AtomicUsize = AtomicUsize::new(0);
            if previous == 0 {
                REPORTED.store(0, Ordering::Relaxed);
            } else if previous != REPORTED.swap(previous, Ordering::Relaxed) && previous & 30 != 0 {
                m.log(&format!(
                    "empty world: map tabs suppressed mask={:03b}, notification feed suppressed={}",
                    (previous >> 1) & 7,
                    previous & 16 != 0
                ));
            }
        }
    }

    /// The filter off; the HUD widget stays known.
    pub(super) fn clear() {
        if let Some(Some(state)) = STATE.get() {
            state[0].store(0, Ordering::Release);
        }
    }

    #[test]
    fn only_story_items_in_the_active_map_are_filtered() {
        use windows_sys::Win32::System::Memory::*;
        let state = [const { AtomicUsize::new(0) }; 2];
        let mut code = stub(0, state.as_ptr() as usize);
        let original = code
            .windows(PROLOGUE.len())
            .position(|w| w == PROLOGUE)
            .unwrap();
        code.truncate(original);
        code.extend([0xb8, 1, 0, 0, 0, 0xc3]); // return true on normal dispatch
        let mut widget = [0u8; 0x140];
        widget[..8].copy_from_slice(&TAB_VTABLE.to_le_bytes());
        widget[0x80..0x84].copy_from_slice(&MAP.to_le_bytes());
        // SAFETY: the synthetic widget covers every read and the private
        // test page returns before executing any title code.
        unsafe {
            let page = VirtualAlloc(
                std::ptr::null(),
                4096,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            );
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
            let run: extern "system" fn(*const u8) -> u32 = std::mem::transmute(page);
            for name in STORY {
                widget[0x134..0x138].copy_from_slice(&name.to_le_bytes());
                state[0].store(0, Ordering::Relaxed);
                assert_eq!(run(widget.as_ptr()), 1);
                state[0].store(1, Ordering::Relaxed);
                assert_eq!(run(widget.as_ptr()), 0);
                widget[0x80] ^= 1;
                assert_eq!(run(widget.as_ptr()), 1);
                widget[0x80] ^= 1;
                widget[0] ^= 1;
                assert_eq!(run(widget.as_ptr()), 1);
                widget[0] ^= 1;
            }
            widget[0x134..0x138].copy_from_slice(&0xd156a1b4u32.to_le_bytes());
            assert_eq!(run(widget.as_ptr()), 1);
            widget[0] ^= 1;
            for name in FEEDS {
                widget[0x134..0x138].copy_from_slice(&name.to_le_bytes());
                state[0].store(0, Ordering::Relaxed);
                assert_eq!(run(widget.as_ptr()), 1);
                // Only the tabs hidden: the feeds show.
                state[0].store(TABS_ON, Ordering::Relaxed);
                assert_eq!(run(widget.as_ptr()), 1);
                state[0].store(FEEDS_ON, Ordering::Relaxed);
                assert_eq!(run(widget.as_ptr()), 0);
                assert_eq!(state[0].load(Ordering::Relaxed), FEEDS_ON | 16);
            }
            // Only the feeds hidden: the story tabs show.
            widget[0] ^= 1;
            for name in STORY {
                widget[0x134..0x138].copy_from_slice(&name.to_le_bytes());
                state[0].store(FEEDS_ON, Ordering::Relaxed);
                assert_eq!(run(widget.as_ptr()), 1);
                state[0].store(FEEDS_ON | TABS_ON, Ordering::Relaxed);
                assert_eq!(run(widget.as_ptr()), 0);
            }
            assert_eq!(VirtualFree(page, 0, MEM_RELEASE), 1);
        }
    }

    #[test]
    fn the_huds_widget_is_remembered_on_every_server_and_read_by_its_name() {
        use windows_sys::Win32::System::Memory::*;
        let state = [const { AtomicUsize::new(0) }; 2];
        let mut code = stub(0, state.as_ptr() as usize);
        let original = code
            .windows(PROLOGUE.len())
            .position(|w| w == PROLOGUE)
            .unwrap();
        code.truncate(original);
        code.extend([0xb8, 1, 0, 0, 0, 0xc3]); // return true on normal dispatch
        let mut hud = [0u8; 0x160];
        hud[NAME..NAME + 4].copy_from_slice(&HUD.to_le_bytes());
        let mut other = [0u8; 0x160];
        other[NAME..NAME + 4].copy_from_slice(&0xd156a1b4u32.to_le_bytes());
        // SAFETY: the synthetic widgets cover every read and the private
        // test page returns before executing any title code.
        unsafe {
            let page = VirtualAlloc(
                std::ptr::null(),
                4096,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            );
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
            let run: extern "system" fn(*const u8) -> u32 = std::mem::transmute(page);
            // Not an empty world (filter off): another widget is shown and not kept.
            assert_eq!(run(other.as_ptr()), 1);
            assert_eq!(state[1].load(Ordering::Relaxed), 0);
            // The HUD is shown, and kept, and nothing about it is filtered.
            assert_eq!(run(hud.as_ptr()), 1);
            assert_eq!(state[1].load(Ordering::Relaxed), hud.as_ptr() as usize);
            assert_eq!(state[0].load(Ordering::Relaxed), 0);
            // The same in an empty world.
            state[1].store(0, Ordering::Relaxed);
            state[0].store(1, Ordering::Relaxed);
            assert_eq!(run(hud.as_ptr()), 1);
            assert_eq!(state[1].load(Ordering::Relaxed), hud.as_ptr() as usize);
            assert_eq!(VirtualFree(page, 0, MEM_RELEASE), 1);
        }
        // Read by its bytes, only while it still has the HUD's name.
        let at = hud.as_ptr() as usize;
        assert_eq!(read_widget(at), Some((false, 0)));
        hud[HUD_ON] = 1;
        hud[OPACITY] = 40;
        std::hint::black_box(&hud); // read through `at`, which the compiler can't see
        assert_eq!(read_widget(at), Some((true, 40)));
        hud[NAME] ^= 1;
        std::hint::black_box(&hud);
        assert_eq!(read_widget(at), None, "made again elsewhere: not this one any more");
        assert_eq!(read_widget(0), None);
    }

    #[test]
    fn the_hud_goes_as_its_fade_out_starts_and_comes_as_it_fades_in() {
        // Frame by frame, as the game did it: (on byte, opacity) -> shown.
        let frames = [
            ((false, 0), false),
            ((true, 3), true),    // a press: fading in
            ((true, 60), true),
            ((true, 100), true),
            ((true, 100), true),  // steady
            ((true, 96), false),  // the fade out starts: gone already
            ((true, 40), false),
            ((true, 0), false),   // faded, the byte not yet 0
            ((true, 0), false),
            ((false, 0), false),
            ((true, 5), true),    // pressed again
            ((true, 100), true),
            ((true, 94), false),  // a fast second press: out...
            ((true, 0), false),
            ((true, 5), true),    // ...and in again, the byte left at 1
        ];
        let mut before = None;
        for (i, ((on, opacity), shown)) in frames.into_iter().enumerate() {
            let said = follow(before, on, opacity);
            assert_eq!(said, shown, "frame {i}");
            before = Some((opacity, said));
        }
        // First seen already on (the game showed it before this was read).
        assert!(follow(None, true, 100));
        assert!(!follow(None, false, 100));
    }
}
