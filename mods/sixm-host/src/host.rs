//! Finds the title larp mapped, and what `mods` needs of it.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};

pub(crate) fn run(module: usize) {
    let mut name = [0u16; 1024];
    // SAFETY: our own module and a buffer of the length given.
    let len = unsafe { GetModuleFileNameW(module as _, name.as_mut_ptr(), name.len() as u32) } as usize;
    let here = PathBuf::from(String::from_utf16_lossy(&name[..len]));
    let Some(dir) = here.parent() else { return };
    let log_path = std::env::var_os("SIXM_HOST_LOG").map(PathBuf::from).unwrap_or_else(|| dir.join("sixm-host.log"));
    if let Some(parent) = log_path.parent() { let _ = std::fs::create_dir_all(parent); }
    if let Ok(log) = std::fs::File::create(log_path) {
        let _ = tracing_subscriber::fmt().with_ansi(false).with_writer(std::sync::Mutex::new(log)).try_init();
    }
    tracing::info!(version=crate::sixm_host_abi_version(), size=crate::sixm_host_api_size(),
        "host: FasterMP mod API bridge (Neo/stock DLL loaders)");
    tracing::info!(module=%here.display(), "host: DLL loaded; locating FasterMP client");
    if crate::EXISTING_API_HOST.load(Ordering::Acquire) {
        tracing::info!("host: existing mod API v4 runner owns FasterMP initialization; bridge standing by");
        return;
    }
    let mods = match client_folder(dir) {
        Ok(folder) => folder,
        Err(e) => {
            tracing::error!("host: not installed: {e}");
            return;
        }
    };
    tracing::info!(folder=%mods.display(), "host: client found; waiting for the title and TLS patches");
    // Before larp makes its swap chain.
    larp_gpu::frame::hook();
    match start(mods) {
        Ok(true) => tracing::info!("host: installed"),
        Ok(false) => {}, // An existing API host will initialize the client.
        Err(e) => tracing::error!("host: not installed: {e}"),
    }
}

/// Prefer the packaged layout, while accepting both DLLs in Neo's mods folder.
fn client_folder(dir: &Path) -> Result<PathBuf, String> {
    if let Some(client) = std::env::var_os("SIXM_CLIENT_DLL") {
        return explicit_client_folder(Path::new(&client));
    }
    let nested = dir.join("sixm");
    if nested.join("sixm.dll").is_file() {
        return Ok(nested);
    }
    if dir.join("sixm.dll").is_file() {
        return Ok(dir.to_owned());
    }
    Err(format!("FasterMP client missing: expected {} or {}", nested.join("sixm.dll").display(), dir.join("sixm.dll").display()))
}

fn explicit_client_folder(client: &Path) -> Result<PathBuf, String> {
    if client.is_absolute() && client.file_name().is_some_and(|n| n.eq_ignore_ascii_case("sixm.dll")) && client.is_file() {
        return Ok(client.parent().unwrap().to_owned());
    }
    Err(format!("SIXM_CLIENT_DLL must name an existing absolute sixm.dll path: {}", client.display()))
}

/// The title's file: larp's launchers name it, as does larp's command line.
fn title_exe() -> Option<PathBuf> {
    std::env::var_os("LARP_GAME_EXE")
        .map(PathBuf::from)
        .or_else(|| std::env::args_os().map(PathBuf::from).find(|a| a.file_name().is_some_and(|n| n.eq_ignore_ascii_case("game_scarlett_master.exe"))))
}

fn start(mods: PathBuf) -> Result<bool, String> {
    let exe = title_exe().ok_or("the title's file is named neither by LARP_GAME_EXE nor the command line")?;
    let file = std::fs::read(&exe).map_err(|e| format!("the title's file is not read: {e}"))?;
    let hash = blake3::hash(&file).to_hex().to_string();
    if larp_game::hooks::hooks(&hash).and_then(|h| h.script).is_none() {
        return Err(format!("unsupported title build (BLAKE3 {hash}); no title hooks were installed"));
    }
    let u32_at = |o: usize| file.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let pe = u32_at(0x3C).ok_or("not a PE file")? as usize;
    let stamp = u32_at(pe + 8).ok_or("not a PE file")?;
    let size = u32_at(pe + 24 + 56).ok_or("not a PE file")?;
    tracing::info!(title=%exe.display(), timestamp=stamp, image_size=size, "host: title verified; looking for its executable image");

    let since = Instant::now();
    let (base, index) = loop {
        if crate::EXISTING_API_HOST.load(Ordering::Acquire) {
            tracing::info!("host: existing mod API v4 runner owns FasterMP initialization; no bridge title hooks installed");
            return Ok(false);
        }
        if let Some(base) = find_image(stamp, size) {
            if let Some(index) = tls_index(base) {
                break (base, index);
            }
        }
        if since.elapsed() > Duration::from_secs(300) {
            return Err("the executable title image and TLS patches were not ready within five minutes".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    tracing::info!(tls_index=index, "host: executable title image found at {base:#x}");
    crate::hooks::TLS_INDEX.store(index, Ordering::Relaxed);
    // SAFETY: set before `mods` reads it, on the only thread of ours.
    unsafe { std::env::set_var("LARP_MODS", &mods) };
    crate::world::install(&hash, base);
    crate::mods::install(&hash, base, &exe)?;
    if crate::mods::api().version != 4 {
        return Err("the bridge was built without the complete FasterMP API v4".into());
    }
    larp_hle::start();
    larp_gpu::overlay::start();
    // No note that sixm is loaded from here: sixm shows its own once the
    // game runs (F8 does nothing before then), drawn with egui.
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_layouts_and_missing_client_are_distinguished() {
        let dir = std::env::temp_dir().join(format!("sixm-layout-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sixm")).unwrap();
        assert!(client_folder(&dir).unwrap_err().contains("FasterMP client missing"));
        std::fs::write(dir.join("sixm.dll"), []).unwrap();
        assert_eq!(client_folder(&dir).unwrap(), dir);
        std::fs::write(dir.join("sixm/sixm.dll"), []).unwrap();
        assert_eq!(client_folder(&dir).unwrap(), dir.join("sixm"));
        assert_eq!(explicit_client_folder(&dir.join("sixm.dll")).unwrap(), dir);
        assert!(explicit_client_folder(Path::new("sixm.dll")).is_err());
        assert!(explicit_client_folder(&dir.join("missing/sixm.dll")).is_err());
        std::fs::remove_file(dir.join("sixm/sixm.dll")).unwrap();
        std::fs::remove_file(dir.join("sixm.dll")).unwrap();
        std::fs::remove_dir(dir.join("sixm")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn raw_pe_buffer_cannot_shadow_the_loaded_executable() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::System::Memory::{VirtualAlloc, VirtualFree, MEM_RESERVE, MEM_RELEASE, PAGE_READWRITE};
        // SAFETY: the current executable remains loaded for the test's lifetime.
        let image = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
        let pe = image + word(image + 0x3c) as usize;
        let stamp = word(pe + 8);
        let size = word(pe + 80);
        let raw = unsafe { VirtualAlloc(std::ptr::null(), 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        assert!(!raw.is_null());
        // A read() buffer contains an identical PE header but no executable
        // mapping or TLS patches. Previously it could win the address scan.
        unsafe { std::ptr::copy_nonoverlapping(image as *const u8, raw.cast::<u8>(), 0x400) };
        let found = find_image(stamp, size);
        unsafe { VirtualFree(raw, 0, MEM_RELEASE) };
        assert_eq!(found, Some(image));
    }
}

/// Whether `len` bytes at `at` can be read.
fn readable(at: usize, len: usize) -> bool {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: only asks about the address.
    let n = unsafe { VirtualQuery(at as _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
    n != 0
        && info.State == MEM_COMMIT
        && info.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0
        && at + len <= info.BaseAddress as usize + info.RegionSize
}

fn word(at: usize) -> u32 {
    // SAFETY: callers check `readable` first.
    unsafe { (at as *const u32).read_unaligned() }
}

/// The allocation that starts with the title's headers.
fn find_image(stamp: u32, size: u32) -> Option<usize> {
    let mut at = 0x10000usize;
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: walks the address space by asking about it.
    while unsafe { VirtualQuery(at as _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) } != 0 {
        let base = info.BaseAddress as usize;
        // Reading the original exe also creates committed MEM_PRIVATE memory
        // beginning with the same MZ/PE header. Only a loaded executable image
        // can contain the loader's TLS patches; a raw file buffer must not win.
        if info.Type == MEM_IMAGE && base == info.AllocationBase as usize && readable(base, 0x400) && word(base) & 0xFFFF == 0x5A4D {
            let pe = base + (word(base + 0x3C) as usize).min(0x300);
            if word(pe) == 0x4550 && word(pe + 8) == stamp && word(pe + 24 + 56) == size {
                return Some(base);
            }
        }
        at = base.checked_add(info.RegionSize)?;
    }
    None
}

/// larp gives the title a TLS slot other than 0 and turns its TLS loads into
/// calls to thunks (`larp-loader` `tls.rs`): the slot is read from one.
fn tls_index(base: usize) -> Option<u32> {
    let pe = base + word(base + 0x3C) as usize;
    let sections = word(pe + 6) & 0xFFFF;
    let table = pe + 24 + (word(pe + 20) & 0xFFFF) as usize;
    for i in 0..sections as usize {
        let s = table + i * 40;
        if word(s + 36) & 0x2000_0000 == 0 {
            continue;
        }
        let (start, len) = (base + word(s + 12) as usize, word(s + 8) as usize);
        if !readable(start, 16) {
            continue;
        }
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: asks about the section's first page.
        unsafe { VirtualQuery(start as _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
        let len = len.min(info.BaseAddress as usize + info.RegionSize - start);
        // SAFETY: within one committed, readable region.
        let code = unsafe { std::slice::from_raw_parts(start as *const u8, len) };
        for (at, w) in code.windows(9).enumerate() {
            if w[0] != 0xE8 || w[5..9] != [0x0F, 0x1F, 0x40, 0x00] {
                continue;
            }
            let rel = i32::from_le_bytes(w[1..5].try_into().unwrap());
            let thunk = (start + at + 5).wrapping_add_signed(rel as isize);
            // `mov r64, gs:[58h]; lea r64, [r64 + index * 8]`.
            if readable(thunk, 17) && word(thunk) & 0x00FF_FBFF == 0x008B_4865 && word(thunk + 5) == 0x58 {
                let sib = usize::from(word(thunk + 11) as u8 & 7 == 4);
                return Some(word(thunk + 12 + sib) / 8);
            }
        }
    }
    None
}
