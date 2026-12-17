//! Brackets FasterMP native creation requests in the local log, at the call boundary.
//! No entity handles, game locations, or player identifiers enter these records.
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Begin,
    Returned { call_ok: bool, ms: u128 },
}

pub(super) fn observe(call: impl FnOnce() -> bool, mut emit: impl FnMut(u64, Phase)) -> bool {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    emit(id, Phase::Begin);
    let start = Instant::now();
    let call_ok = call();
    emit(id, Phase::Returned { call_ok, ms: start.elapsed().as_millis() });
    call_ok
}

#[derive(Clone, Copy)]
pub(super) enum Operation {
    Ped,
    Clone,
    Vehicle { origin: &'static str, model: u64, pending: usize },
}
impl Operation {
    fn name(self) -> &'static str {
        match self { Self::Ped => "ped", Self::Clone => "clone", Self::Vehicle { .. } => "vehicle" }
    }
}

fn line(operation: Operation, id: u64, phase: Phase) -> String {
    let op = operation.name();
    let context = match operation {
        Operation::Vehicle { origin, model, pending } => format!(" origin={origin} model={model:016x} pending={pending}"),
        _ => String::new(),
    };
    match phase {
        Phase::Begin => format!("spawn_call begin req={id} op={op}{context}"),
        Phase::Returned { call_ok, ms } => format!(
            "spawn_call return req={id} call_ok={} ms={} op={op}{context}",
            u8::from(call_ok), ms.min(60_000)
        ),
    }
}

const MAX_LOG: u64 = 64 * 1024;

// Keep the terminal few calls even when LARP's info messages are filtered.
// This is a normal call-site write, never an exception handler; no native
// executes while the lock is held. Failure to log cannot fail a spawn.
fn append(dir: &std::path::Path, row: &str, max: u64) -> std::io::Result<()> {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    fs::create_dir_all(dir)?;
    let path = dir.join("sixm-spawn.log");
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 { return Ok(()); }
            }
            if meta.len().saturating_add(row.len() as u64) > max {
                fs::rename(&path, dir.join("sixm-spawn-prev.log"))?;
            }
        }
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    OpenOptions::new().create(true).append(true).open(path)?.write_all(row.as_bytes())
}

fn record(line: &str) {
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_write) = WRITE.try_lock() else { return };
    let Some(dir) = crate::crash::logs() else { return };
    let Ok(at) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else { return };
    let row = format!("utc={} pid={} build={} {line}\n", at.as_secs(), std::process::id(), crate::update::BUILD);
    let _ = append(&dir, &row, MAX_LOG);
}

pub(super) fn trace(m: &larp_mod_api::Mod, operation: Operation, call: impl FnOnce() -> bool) -> bool {
    observe(call, |id, phase| {
        let row = line(operation, id, phase);
        record(&row);
        m.log(&row);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn bounded_file_keeps_recent_rows_when_info_logging_is_unavailable() {
        let dir = std::env::temp_dir().join(format!("sixm-spawn-test-{}", std::process::id()));
        let now = dir.join("sixm-spawn.log");
        let prev = dir.join("sixm-spawn-prev.log");
        append(&dir, "a\n", 4).unwrap();
        append(&dir, "b\n", 4).unwrap();
        append(&dir, "c\n", 4).unwrap();
        assert_eq!(std::fs::read_to_string(&prev).unwrap(), "a\nb\n");
        assert_eq!(std::fs::read_to_string(&now).unwrap(), "c\n");
        append(&dir, "d\n", 4).unwrap();
        append(&dir, "e\n", 4).unwrap();
        assert_eq!(std::fs::read_to_string(&prev).unwrap(), "c\nd\n");
        assert_eq!(std::fs::read_to_string(&now).unwrap(), "e\n");
        std::fs::remove_file(now).unwrap();
        std::fs::remove_file(prev).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn local_lines_contain_only_type_request_number_result_and_bounded_duration() {
        let op = Operation::Vehicle { origin: "ambient", model: 0x42, pending: 2 };
        assert_eq!(line(op, 1, Phase::Begin),
            "spawn_call begin req=1 op=vehicle origin=ambient model=0000000000000042 pending=2");
        for (op, name) in [(Operation::Ped, "ped"), (Operation::Clone, "clone")] {
            assert_eq!(line(op, 7, Phase::Begin), format!("spawn_call begin req=7 op={name}"));
            assert_eq!(line(op, 7, Phase::Returned { call_ok: false, ms: u128::MAX }),
                format!("spawn_call return req=7 call_ok=0 ms=60000 op={name}"));
        }
    }


    #[test]
    fn paired_events_bracket_the_call_and_preserve_its_result() {
        for result in [false, true] {
            let marks = RefCell::new(Vec::new());
            let mut ids = Vec::new();
            let returned = observe(|| {marks.borrow_mut().push("call"); result}, |id, phase| {
                ids.push(id);
                match phase {
                    Phase::Begin => marks.borrow_mut().push("begin"),
                    Phase::Returned { call_ok, .. } => { assert_eq!(call_ok, result); marks.borrow_mut().push("return"); }
                }
            });
            assert_eq!(returned, result);
            assert_eq!(*marks.borrow(), ["begin","call","return"]);
            assert_eq!(ids[0], ids[1]);
        }
    }

    #[test]
    fn separate_requests_have_separate_ids() {
        let mut ids = vec![];
        for _ in 0..2 { observe(|| true, |id, phase| if phase == Phase::Begin { ids.push(id); }); }
        assert_ne!(ids[0],ids[1]);
    }
}
