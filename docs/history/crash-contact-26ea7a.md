> Historical note. The [guard definitions](../../mods/sixm/src/native_guards.rs) still distinguish a missing surface (`CONTACT_EMPTY`) from a valid contact.

# Missing vehicle contact surface, 10 December 2026

The 13:08:09 Brisbane crash in client build 73 was an access violation at
title RVA `26EA7A`, reading address `38` with `R14=0`. Its caller returned to
`2C7B51` in the vehicle-part contact pass. The controller changes are unrelated
to this native call stack.

Offline IDA analysis and direct PE-byte verification agree on the executable
SHA-256 `e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993`.
The caller reloads the contact entry into RDX at `2C7B38`, then passes it to
`26E850`. The sampler saves that argument in R14 and reads `[R14+38]` after
entering TLS lock bookkeeping. A prior handle check does not make this later
load non-null.

The guard replaces only the call and following SIMD load at `2C7B4C`. A null
RDX takes the caller's original no-contact path at `2C7808`: store the loop's
zero XMM6 vector and continue normal per-part finalization at `2C7812`. The
sampler is never entered on this path, so none of its TLS counters or locks
need unwinding. Valid contacts call the original sampler with unchanged stack
layout and arguments, replay the displaced load, then resume the original
store at `2C7B5A`.

Installation requires exact patch, argument-setup, zero-initialization and
fallback signatures. It uses the existing peer-thread suspension and
instruction-pointer checks. The allocated stub remains process-owned across
mod reloads.

Validation:

- All four byte signatures match the actual game executable and the IDA input
  identity above.
- An executable Windows x64 harness checks absent, present, absent and present
  contacts. Missing contacts zero the output without calling the sampler;
  valid contacts preserve surface, handle, point and nonzero fifth argument.
- All 114 FasterMP library tests pass.

This is a targeted fix for the recorded null argument. The evidence does not
identify which entity originally cleared that slot, or establish protection
against stale non-null pointers or other historical crash signatures. The
ownership burst immediately before the fault shares existing parked cars;
it is not evidence of seven new vehicle creations.
