//! The worker owns every COM object. The only opaque pointers crossing this
//! boundary are returned by the paired SDK functions in direct.c.
use super::*;
use polling::{Backend, hat};
use std::ffi::c_void;
use std::mem::{align_of, size_of};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
};

#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    guid: [u8; 16],
    product: u32,
    name: [u16; 128],
}
#[repr(C)]
struct Layout {
    axes: u32,
    hats: u32,
    buttons: u32,
    codes: [u32; 352],
    low: [i32; 64],
    high: [i32; 64],
}
#[repr(C)]
struct Reading {
    axes: [i32; 64],
    hats: [u32; 32],
    buttons: [u8; 256],
}
const _: () = {
    assert!(size_of::<Entry>() == 276 && align_of::<Entry>() == 4);
    assert!(size_of::<Layout>() == 1932 && align_of::<Layout>() == 4);
    assert!(size_of::<Reading>() == 640 && align_of::<Reading>() == 4);
};
type Handle = *mut c_void;
unsafe extern "C" {
    fn sixm_di_start() -> Handle;
    fn sixm_di_notice(ctx: Handle) -> i32;
    fn sixm_di_finish(ctx: Handle);
    fn sixm_di_scan(ctx: Handle, out: *mut Entry, capacity: u32) -> i32;
    fn sixm_di_open(ctx: Handle, window: Handle, item: *const Entry, layout: *mut Layout)
    -> Handle;
    fn sixm_di_facts(controller: Handle, axes: u32, facts: *mut Facts);
    fn sixm_di_read(controller: Handle, out: *mut Reading) -> i32;
    fn sixm_di_close(controller: Handle);
}

pub(crate) fn foreground(window: usize) -> bool {
    let h = window as Handle;
    let mut pid = 0;
    // SAFETY: only window queries, with valid local storage for process id.
    unsafe {
        !h.is_null()
            && IsWindow(h) != 0
            && GetAncestor(h, GA_ROOT) == h
            && GetForegroundWindow() == h
            && GetWindowThreadProcessId(h, &mut pid) != 0
            && pid == std::process::id()
    }
}
fn direction(angle: u32) -> i32 {
    if angle >= 36000 {
        0
    } else {
        (((angle + 2250) / 4500) % 8 + 1) as i32
    }
}
impl Entry {
    fn label(&self) -> String {
        let end = self
            .name
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(self.name.len());
        let name = String::from_utf16_lossy(&self.name[..end])
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect::<String>();
        if name.trim().is_empty() {
            "Unnamed controller".into()
        } else {
            name
        }
    }
}
struct Controller {
    handle: Handle,
    token: u64,
    guid: [u8; 16],
    id: Id,
    name: String,
    layout: Layout,
    slots: Vec<usize>,
    omitted: Vec<usize>,
}
impl Drop for Controller {
    fn drop(&mut self) {
        // SAFETY: uniquely owned successful open; Context still live.
        unsafe {
            sixm_di_close(self.handle);
        }
    }
}

impl Controller {
    fn sample(&self) -> Option<Device> {
        let mut state = Reading {
            axes: [0; 64],
            hats: [u32::MAX; 32],
            buttons: [0; 256],
        };
        // SAFETY: owned controller, writable repr(C) output of checked size.
        if unsafe { sixm_di_read(self.handle, &mut state) } == 0 {
            return None;
        }

        let axes = self
            .slots
            .iter()
            .map(|&n| {
                let (lo, hi) = (self.layout.low[n], self.layout.high[n]);
                normalize(state.axes[n], lo, hi)
            })
            .collect::<Option<Vec<_>>>()?;
        let mut buttons = state.buttons[..self.id.buttons]
            .iter()
            .map(|b| b & 0x80 != 0)
            .collect();
        for &angle in &state.hats[..self.id.hats] {
            hat(&mut buttons, direction(angle));
        }
        Some(Device {
            id: self.id.clone(),
            counts: self.slots.iter().map(|&n| state.axes[n]).collect(),
            slots: self.slots.clone(),
            omitted: self.omitted.clone(),
            name: self.name.clone(),
            epoch: 0,
            axes,
            buttons,
        })
    }
}

fn normalize(x: i32, lo: i32, hi: i32) -> Option<f32> {
    if lo >= hi {
        return None;
    }
    Some(((x.clamp(lo, hi) as f64 - lo as f64) / (hi as f64 - lo as f64)) as f32)
}

struct Scanner {
    ctx: Handle,
    retry: Option<Instant>,
}
impl Scanner {
    fn start() -> Option<Self> {
        // SAFETY: this context belongs to the discovery thread only.
        let ctx = unsafe { sixm_di_start() };
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx, retry: None })
        }
    }

    fn changed(&mut self, after_scan: bool) -> bool {
        // A missing registration uses a timer, not a real change notice.
        // Even if the scan took longer than the timer, publish that result.
        if skip_retry(after_scan, self.retry) {
            self.retry = Some(Instant::now());
            return false;
        }
        if self
            .retry
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return false;
        }
        // SAFETY: only registers/consumes the atomic HID notice on this owner.
        let result = unsafe { sixm_di_notice(self.ctx) };
        self.retry = (result < 0).then(Instant::now);
        result != 0
    }
    fn scan(&mut self) -> Option<Vec<Entry>> {
        let mut entries = vec![
            Entry {
                guid: [0; 16],
                product: 0,
                name: [0; 128]
            };
            64
        ];
        loop {
            // SAFETY: synchronous SDK enumeration writes at most capacity entries.
            let n = unsafe { sixm_di_scan(self.ctx, entries.as_mut_ptr(), entries.len() as u32) };
            let n = usize::try_from(n).ok()?;
            if n <= entries.len() {
                entries.truncate(n);
                break;
            }
            if entries.len() >= 4096 {
                return None;
            }
            entries.resize(entries.len() * 2, entries[0]);
        }

        Some(entries)
    }
}
impl Drop for Scanner {
    fn drop(&mut self) {
        // SAFETY: unregister (including outstanding callbacks) before release.
        unsafe {
            sixm_di_finish(self.ctx);
        }
    }
}

pub(super) struct Direct {
    ctx: Handle,
    pub(super) window: usize,
    live: Vec<Controller>,
    skipped: Vec<String>,
    token: u64,
    discovery: search::Search<Option<Vec<Entry>>>,
    retry: Option<Instant>,
}
impl Drop for Direct {
    fn drop(&mut self) {
        self.live.clear();
        // SAFETY: no remaining controller references; same dedicated thread.
        unsafe {
            sixm_di_finish(self.ctx);
        }
    }
}
impl Direct {
    pub(super) fn start() -> Option<Self> {
        let discovery = search::Search::start(Scanner::start, Scanner::changed, Scanner::scan)?;
        // SAFETY: paired with finish in Drop; created only on the worker.
        let ctx = unsafe { sixm_di_start() };
        if ctx.is_null() {
            return None;
        }
        Some(Self {
            ctx,
            window: 0,
            live: Vec::new(),
            skipped: Vec::new(),
            token: 0,
            discovery,
            retry: None,
        })
    }
    pub(super) fn invalidate(&mut self) {
        self.window = 0;
        self.live.clear();
        self.discovery.request();
    }
    fn reconcile(&mut self, entries: Vec<Entry>) -> Option<()> {
        self.skipped.clear();
        let mut counts = std::collections::HashMap::new();
        for e in &entries {
            *counts.entry(e.guid).or_insert(0usize) += 1;
        }
        self.live.retain(|d| counts.get(&d.guid) == Some(&1));
        for item in entries {
            if self.live.iter().any(|d| d.guid == item.guid) {
                continue;
            }
            if item.guid == [0; 16] || counts[&item.guid] != 1 {
                self.skipped
                    .push(format!("{}: ambiguous instance", item.label()));
                continue;
            }
            if self.live.len() >= LIMIT {
                self.skipped.push(format!("{}: reader limit", item.label()));
                continue;
            }
            if !foreground(self.window) {
                return None;
            }
            // SAFETY: Layout holds only C integers. Output and descriptor are
            // valid for the synchronous open; the API does not retain either.
            let mut layout: Layout = unsafe { std::mem::zeroed() };
            let dev = unsafe { sixm_di_open(self.ctx, self.window as Handle, &item, &mut layout) };
            if dev.is_null() {
                self.skipped.push(format!(
                    "{}: open, range or layout unsupported",
                    item.label()
                ));
                continue;
            }
            let axes = layout.axes as usize;
            let buttons = layout.buttons as usize;
            let hats = layout.hats as usize;
            let (slots, omitted): (Vec<_>, Vec<_>) =
                (0..axes).partition(|&n| layout.low[n] < layout.high[n]);
            // Include every original slot and the invalid-range sentinels in
            // the saved signature. A layout change never shifts a binding.
            let mut signature = layout.codes[..axes + buttons + hats].to_vec();
            for i in 0..axes {
                signature.extend([layout.low[i] as u32, layout.high[i] as u32]);
            }
            let id = Id {
                local: format!("di:{:032x}", u128::from_le_bytes(item.guid)),
                layout: signature,
                vendor: item.product as u16,
                product: (item.product >> 16) as u16,
                axes: slots.len(),
                buttons,
                hats,
            };
            self.token += 1;
            self.live.push(Controller {
                handle: dev,
                slots,
                omitted,
                token: self.token,
                guid: item.guid,
                id,
                name: item.label(),
                layout,
            });
        }
        self.retry = (!self.skipped.is_empty()).then(Instant::now);
        Some(())
    }
}
#[repr(C)]
pub(super) struct Facts {
    pub caps_hr: i32, pub center_hr: i32,
    pub flags: u32, pub kind: u32, pub period: u32, pub resolution: u32,
    pub driver: u32, pub firmware: u32, pub center: u32,
    pub object_hr: [i32;64], pub actuator: [u32;64],
}
const _: () = assert!(size_of::<Facts>() == 548 && align_of::<Facts>() == 4);

impl Direct {
    pub(super) fn facts(&self, id: &Id) -> Option<Facts> {
        let d = self.live.iter().find(|d| d.id == *id)?;
        // SAFETY: integer-only zeroable repr(C), owned live handle on reader thread.
        unsafe {
            let mut facts: Facts = std::mem::zeroed();
            sixm_di_facts(d.handle, d.layout.axes, &mut facts);
            Some(facts)
        }
    }
}

impl Backend for Direct {
    type Token = u64;
    fn read(&mut self) -> Option<Vec<Result<(u64, Device), String>>> {
        // FasterMP's swapchain window, not an arbitrary window with the same PID.
        let window = sixm_egui::status().window;
        if !foreground(window) {
            self.live.clear();
            self.window = 0;
            return None;
        }
        if window != self.window {
            self.live.clear();
            self.window = window;
            self.discovery.request();
        }
        if self
            .retry
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(3))
        {
            self.discovery.request();
            self.retry = None;
        }
        match self.discovery.take() {
            Some(Some(entries)) => self.reconcile(entries)?,
            Some(None) => {
                self.retry = Some(Instant::now());
            }
            None => {}
        }
        let mut result = Vec::new();
        if self.discovery.failed() {
            result.push(Err("Device search unavailable".into()));
        }
        let before = self.live.len();
        self.live.retain(|d| {
            if let Some(sample) = d.sample() {
                result.push(Ok((d.token, sample)));
                true
            } else {
                self.skipped
                    .push(format!("{}: read lost; retrying", d.name));
                false
            }
        });
        if self.live.len() != before {
            self.discovery.request();
        }
        result.extend(self.skipped.iter().cloned().map(Err));
        if !foreground(window) {
            self.live.clear();
            self.window = 0;
            return None;
        }
        Some(result)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn clamp_outside_range_without_inventing_a_missing_axis() {
        assert_eq!(super::normalize(-1, 0, 65535), Some(0.));
        assert_eq!(super::normalize(65536, 0, 65535), Some(1.));
        assert_eq!(super::normalize(0, 0, 0), None);
        assert_eq!(super::normalize(0, -100, 100), Some(0.5));
    }
    #[test]
    fn pov_cardinals_diagonals_wrap_and_release() {
        for i in 0..8 {
            assert_eq!(super::direction(i * 4500), i as i32 + 1);
        }
        assert_eq!(super::direction(35999), 1);
        assert_eq!(super::direction(u32::MAX), 0);
        assert_eq!(super::direction(65535), 0);
    }
}

fn skip_retry(after_scan: bool, retry: Option<Instant>) -> bool {
    after_scan && retry.is_some()
}
#[test]
fn a_due_timer_is_not_an_event_after_a_slow_scan() {
    let due = Some(Instant::now() - Duration::from_secs(4));
    assert!(skip_retry(true, due));
    assert!(!skip_retry(false, due));
    assert!(!skip_retry(true, None));
}
