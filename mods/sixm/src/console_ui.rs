//! Paint the native FasterMP terminal in a passive browser pane.
//! Typing and execution remain in console.rs. This pane has no IPC callbacks.
use larp_mod_api::Mod;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

pub const OWNER: &str = "sixm-system-console";
const ENTRY: &str = "index.html";
const FILES: &[(&str, &[u8])] = &[
    (ENTRY, include_bytes!("console_ui/index.html")),
    ("console.css", include_bytes!("console_ui/console.css")),
    ("console.js", include_bytes!("console_ui/console.js")),
];

#[derive(Default)]
struct Pane {
    visible: bool,
    last: Option<(u64, usize, String, String)>,
    attempted: Option<Instant>,
    prewarm_checked: bool,
    disabled: bool,
}

static PANE: LazyLock<Mutex<Pane>> = LazyLock::new(|| Mutex::new(Pane::default()));
fn pane() -> std::sync::MutexGuard<'static, Pane> {
    PANE.lock().unwrap_or_else(|e| e.into_inner())
}

fn mount(s: &mut Pane) {
    if s.disabled
        || crate::nui::has_page(OWNER)
        || s.attempted
            .is_some_and(|t| t.elapsed() < Duration::from_secs(8))
    {
        return;
    }
    s.attempted = Some(Instant::now());
    let assets: BTreeMap<String, Vec<u8>> = FILES
        .iter()
        .map(|(k, v)| ((*k).into(), v.to_vec()))
        .collect();
    let _ = crate::nui::mount(OWNER, ENTRY, assets);
}

pub fn prewarm(m: &Mod) {
    let mut s = pane();
    if s.prewarm_checked || m.seconds() < 2.7 {
        return;
    }
    s.prewarm_checked = true;
    s.disabled = m.data_dir().join("no-nui-console.txt").exists();
    mount(&mut s);
}
pub fn show(stamp: (u64, usize, String, String), model: impl FnOnce() -> Value) -> bool {
    let mut s = pane();
    if s.disabled {
        return false;
    }
    if !crate::nui::has_page(OWNER) {
        s.last = None;
        s.visible = false;
        mount(&mut s);
    }
    if !crate::nui::page_ready(OWNER) {
        return false;
    }
    if s.last.as_ref() != Some(&stamp) {
        if crate::nui::send(OWNER, model()).is_err() {
            if s.visible && crate::nui::visibility(OWNER, false).is_err() {
                // A failed hide must not strand the console on the game window.
                crate::nui::unmount(OWNER);
                s.last = None;
            }
            s.visible = false;
            return false;
        }
        s.last = Some(stamp);
    }
    if !s.visible {
        s.visible = crate::nui::visibility(OWNER, true).is_ok();
    }
    s.visible
}
pub fn hide() {
    let mut s = pane();
    if s.visible && crate::nui::visibility(OWNER, false).is_err() {
        // A failed hide must not strand the console on the game window.
        crate::nui::unmount(OWNER);
        s.last = None;
    }
    s.visible = false;
}
pub fn unload() {
    hide();
    crate::nui::unmount(OWNER);
}
