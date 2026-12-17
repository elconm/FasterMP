> Historical note. For the current set, see the [installer](../../mods/sixm/src/crashfix.rs), including the vehicle lookup guard.

# Native crash guards (p11.43 / client build 41)

This release retains protocol 11 and all build-40 behavior, adding guards for
null reads observed in the matching 1.0.2.1 title image. It does not change the
game executable on disk or invent entity pointers on failed lookups.

| Site (title RVA) | Handling |
| --- | --- |
| `35F43BA` | An absent vehicle lookup takes the existing early return `35F650E`; valid flag tests and byte loads are replayed. |
| `1537542` | After setup, either missing allocation takes the existing failure/cleanup path `15375A8`. Partial owned allocations are released by the original title cleanup. |
| `1537562` | Rechecks the primary record after the intervening helper, preserving the original unsigned comparison flags on success. |
| `15373FA` | Checks the record array before the indexed read and preserves the original status-3/status-4 branches. |
| `153744C` | Protects the second scan of the same array, preserving its record-count arithmetic. |
| `810BB0` | Loading a save or changing the mode destroys the old world's objects from a list; one can already be gone with another. The title's own registry check is kept, but a gone object is left be instead of stopping the game. |
| `33AE923` | A character's ground check whose contact list is gone while its count is not (seen at a teleport) takes the check's own no-contact return at `33AE9D3`. |

The setup/cleanup contract was checked against the existing IDA database whose
recorded input SHA-256 is
`e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993`.
Setup allocates a 40-byte record and an 848-byte block, stores the record and
array at `+590h`/`+598h`, and can publish active state with null allocations.
The existing failure path releases whichever owned allocations exist and resets
the state. The reports establish null member reads; they do not establish why
allocation or component lifetime failed in each run.

Every patch requires the named title image and exact original instruction
bytes. Generated stubs contain only title continuations and live until process
exit, so a FasterMP DLL reload cannot invalidate their code. Stubs become read/execute
before publication and both their code and patched sites are cache-flushed.
Installation opens peer threads before suspension, stops them, checks their
instruction pointers using explicitly 16-byte-aligned contexts, rechecks the
original bytes, writes the jump and resumes every peer. Missing/exited snapshot
threads are handled; inability to inspect a live peer or a peer within the patch
site refuses installation. A normal game restart is recommended after updating.

## Validation

The native regression tests execute the emitted x64 code, covering absent and
partial allocations, disabled/valid vehicle records, both array loops, original
byte/vector loads, indexed records and unsigned comparison flags. The installer
test executes patched memory and verifies that mismatched original bytes refuse
installation. All source-site byte signatures were also checked against the
matching game executable.

These checks cover the guarded faults and installation mechanics. They do not
prove that every multiplayer/rendering crash is resolved. Other historical
faults and the independent pose-hook unload lifecycle remain separate work.
A two-client proximity soak is still required for end-to-end confirmation.

A load-only smoke test (`tools/verify_guard_install.py`) maps the actual
loader-prepared title without running its entry point or starting graphics,
loads the built release DLL through a minimal API registration host, and checks
both installation log results and the five in-memory jumps. This passed after
the explicit context-alignment correction. It is not a multiplayer gameplay
reproduction; the initial graphics smoke did not establish guard installation.

For release builds, use the pinned Rust toolchain and the installed MSVC
C++ environment. Rust's path mapping does not cover vendored Luau's native
`__FILE__` strings. Before signing, scrub only the diagnostic prefixes:

```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
cargo build --offline --release -p sixm
Copy-Item target/release/sixm.dll dist/sixm.dll
python tools/scrub_build_paths.py dist/sixm.dll
```

The scrubber refuses matches outside non-executable `.rdata`, preserves every
string's length and every executable-section byte, and leaves assertions and
runtime checks enabled. Scan the final DLL for the builder's path in ASCII and
UTF-16, then sign and package those exact final bytes. Preserve the existing
release key; verify the signature against the key embedded in `update.rs` and
the DLL hash against `update.json`.
