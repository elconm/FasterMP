# FasterMP host bridge for Larp ports

This is a separate DLL for Neo's existing mod loader. It does not modify or
recompile Neo. Its runtime supplies the full FasterMP mod API v4, invokes
`larp_mod_main`, schedules script ticks and native calls, polls host input,
and supports typed text and native fallback panels. FasterMP's own embedded NUI
helper continues to render the browser menus.

The standard FasterMP launcher now bundles this host for Larp-derived Windows
ports with native DLL loading. It sets `SIXM_CLIENT_DLL` to the installed
client's absolute path and `SIXM_HOST_LOG` to its startup log. Manual installs
can keep both DLLs together. A complete existing mod API v4 host takes
precedence: the bridge's API entry point signals its worker to stand down.
The DLL is pinned for the process lifetime so a loader cannot unload its
worker after inspecting exports. Unsupported title hashes are rejected
before title hooks are installed. Ports with a different image/TLS loader
or no DLL loader need additional integration; arbitrary ports are not verified.

Neo Test 5's loader calls `LoadLibraryW`; it does not implement FasterMP's API.
Loading `sixm.dll` alone therefore does not initialize FasterMP. Install the bridge
in the top-level mods folder and FasterMP in its nested folder:

```text
LarpNeo/
  bin/larp.exe             # original Neo, unchanged
  mods/sixm_host.dll       # Neo loads this
  mods/sixm/sixm.dll       # the bridge initializes this
```

The bridge and its required loader/hook sources live in this repository on
`main` and share the client's complete API v4 crate. No older API table is
relabelled or passed off as compatible. Stock Larp 1.3.0 and Neo Test 5 have
passed startup loading checks; other runner/title versions need verification.

The bridge also accepts `sixm.dll` beside `sixm_host.dll`, including in
`LarpNeo/bin/mods`. A nested client takes precedence if both exist. In the flat
layout the bridge initializes only `sixm.dll`, so it does not reload itself or
Neo's other native mods. A missing client is reported immediately, before title discovery.

Test 5 scans its mod folders only once at process startup. It ignores
`LARP_MODS` when choosing those folders, skips the entire scan when
`LARP_NO_MODS=1`, and deduplicates by file name before attempting a load. Thus an
old or broken `mods/sixm_host.dll` can hide another copy in `bin/mods`, even if
the first copy fails. Its `Mod ... loaded` / `Mod ... did not load (Windows
error ...)` line is in the Neo launcher log, not just the bridge log.

Build from an MSVC developer shell:

```powershell
cargo test --offline -p sixm-host -p solo-hle --lib
cargo build --offline --release -p sixm-host
```

Run `tools/Install-NeoBridge.ps1` with `-NeoRoot`, `-SixmDll`, and `-LarpProfile`
(the existing regular launcher's JSON profile). It copies save data only when
Neo has none, sets up a separate mod configuration and cache, and adds
`Play FasterMP Neo.cmd`. It does not replace the regular launcher's profile.

The isolated Neo profile uses **Home** for the FasterMP browser, **F8** for the
console and **F3** for the spawn menu. Neo keeps F7 for first-person view.
The original title, executable and existing FasterMP warm cache stay unchanged.
Neo's first shader cache build can be lengthy; regular Larp shader/image caches
are not reused because Neo Test 5 explicitly uses different keys and formats.

Check `mods/sixm-host.log` for the actual API version/size, successful title/TLS
discovery, native count, mod initialization and NUI errors. `logs/sixm-control.txt`
accepts host commands, for example `test1 mod sixm nui status`, on the game
thread once the bridge is ready. Do not claim working NUI from a successful
build alone: verify the browser menu in a real Neo session.

`host: installed` now requires FasterMP's entry point to have registered script
ticks. Unsupported titles, native discovery failures, script-hook failures and
client initialization failures propagate to `host: not installed` instead of
producing a misleading success message.

Current validation: seven host/input tests pass. The published NVIDIA Neo Test 5
loads the built bridge with API version 4, table size 184. Startup probes confirm
the nested layout, flat `bin/mods` layout, immediate missing-client error, and
Neo's duplicate-name and disabled-mod behavior. Those probes intentionally stop
at a missing game executable; they are not Neo gameplay tests. Live NUI
rendering, native calls and input capture still need a real Neo run.

Run `tools/Check-NeoBridge.ps1 -NeoRoot C:\path\to\LarpNeo` for a read-only
report of the selected DLL, ignored duplicates, client layout, disable switch
and relevant existing log evidence. This does not launch or close the game.
