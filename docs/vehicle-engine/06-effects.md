# Doors, lighting and vehicle signals

**Scope.** RVAs are for the title database copy examined for this task. Catalog-only labels, decompiled bodies and previous in-game evidence are distinguished below. No game was run.

## Doors: the read path exists; the current packet discards angle

`mods/sixm/src/world.rs:151-158` reads six doors and turns each ratio above 0.1 into an open bit. The setter at lines 180-185 sends open or shut. This cannot convey an intermediate angle. Keep missing and broken distinct from closed: the native's missing-record fallback and a valid shut door can both read zero. Break state is separately sampled/applied in `mods/sixm/src/damage.rs:99-101,150-155`.

| Operation | Static path and ABI |
|---|---|
| Read ratio | title+0x4A86410 calls title+0x4AAC040 at title+0x4A86441. RCX = address of 16-byte GUID, EDX = door index from argument block +0x10. Result is returned as a float in XMM0, copied into the zeroed native result slot. Worker resolves GUID via title+0xD35050, type-checks byte +0xFA, resolves the component from entity handle +0x9C via title+0x4F1BF10; title+0x51F88F0 takes the component's dword +0x24, qword +0x30 and the index. For a present door record r, it reads `float(*(ptr*)(r+0x08)+0x08)` and clamps. Prior shut=0/open=1 readback is recorded in `crates/larp-mod-api/natives/ours.json:443-457`. This does not prove a writable target at that offset. |
| Open | title+0x4A92E20 → title+0x4A9DAD0 at title+0x4A92E61. Wrapped GUID in RCX, index in EDX, two booleans R8B/R9B from argument block +0x18/+0x20. FasterMP passes false,false. |
| Shut | title+0x4A92E90 → title+0x4A9D9C0 at title+0x4A92EC9. Wrapped GUID, index, boolean R8B from +0x18; FasterMP passes false. |
| Door control | title+0x4A92C20, catalog signature (vehicle, door, int, float). Candidate for displaying intermediate positions; float meaning, physics effects and behavior when a ped owns the door require verification. |
| Latched | title+0x4A92D40, catalog signature (vehicle, door, bool, bool, int). Not synonymous with angle or broken. |

## Lights and audible signals

SET_VEHICLE_LIGHTS at title+0x4A93C10 copies the GUID, takes a 32-bit mode from argument block +0x10 and calls title+0x58E01F0 at title+0x4A93C41. This does **not** establish a headlamp readback, high-beam intensity, brake-lamp state or indicator/blink phase.

The audio catalog names SET_HORN_ENABLED (title+0x4BF8AE0) and SET_SIREN_WITH_NO_DRIVER (title+0x4BF9430). Their names describe eligibility, not a horn press/release or a siren's actual audible mode. No proof from those names that they start audio or expose its phase. Do not broadcast these booleans as “horn sounding” or “siren active.”

## Worker details and limits

- title+0x51F88F0 is **linear search**, not direct indexing: signed count must be positive, record stride 0xC0, dword at +0x60 compared to requested door index. Returns null if not found. So missing doors on bikes do not require six dummy records. The record-to-state pointer at +0x08 is assumed valid by the getter for a found record; that is not a lifetime guarantee outside the engine call.
- Open resolves the GUID via title+0xD35050 then delegates to title+0x4A9DB30(entity, index, bool, bool). Shut similarly delegates to title+0x4A9DA10(entity, index, bool). Control uses two dwords at argument block +0x10/+0x18, then `vmovss xmm3,[args+0x20]`, and calls title+0x4A9DF90 at title+0x4A92C5A. Latch wrapper converts the final dword to a boolean too, before calling title+0x4A9DD60 at title+0x4A92D8D. None of these prove force-free door pose control.
- Lights worker title+0x58E01F0 resolves the GUID and forwards (entity, mode) to title+0x58E0240. Do not infer other lamp/siren state from this mode.

## Required game checks

1. For an intact four-door car, sample each door through a slow swing and compare the local and replicated ratio at 0, .25, .5, .75 and 1. Check missing/broken on bike and damaged car separately. If evaluating door control, read ratio back next tick and test a seated ped entering/exiting concurrently; require no unexpected detach, collision displacement or accumulating force. Don't write the getter's state address.
2. Test auto/off/on at night and in daylight, then toggle high beam with brake/reverse off. Next toggle braking, reverse and one indicator side at a time at rest. Compare front and rear material emissions on both screens against per-lamp readback. Require brake independent of headlight mode, correct side + shared blink phase at reconnect, and no forced lamps on the authoritative driver after ownership transfer.
3. Distinguish **horn enabled**, **held**, **audible**, and **one-shot**: tap 100 ms, hold 2 s, release, repeat while horn disabled; connect a late observer during hold. Require one audible start/stop per event, no old tap replayed on join and no sound left after despawn. Changing SET_HORN_ENABLED alone must not count as a successful horn start.
4. On an emergency car separately test lightbar-only, audible steady siren, alternate tone, occupancy loss and muted audio; repeat on a car without a siren. Compare light phase and sound mode before/after driver exit, ownership migration and reconnect. SET_SIREN_WITH_NO_DRIVER is a policy, not evidence of those states.
5. **Unknown, do not implement from guessed offsets:** a confirmed writer and reader for individual headlights, high-beam/brake/reverse, indicator and hazard phases; a horn edge/hold and siren mode/phase source and their force-independent presentation paths. Follow the lamp material update and audio event producer, and distinguish requested, allowed and currently presented state against the checks above. Reliable edges for short taps; baseline current held state and effect phase for late join. No in-game checks performed here.


## Accessory dispatch evidence

- **Lighting mode is not a bitfield.** title+0x58E0240 resolves a component via title+0x4E9DBE0(entity+0x9C handle). On this build, mode 2 sends property key title+0x6700B88 with value 1; mode 1 sends that key with value 0; both send key title+0x66CEA34 with value 0. Calls to the same property dispatcher title+0x19B8E40 occur at title+0x58E02B2, title+0x58E0307 and title+0x58E0343. Mode 0 and modes ≥3 do not make either dispatch. The property labels themselves are unresolved: do not assume mode 0 restores automatic illumination, or that a high-beam state can be read from one of these keys.
- **Audio wrappers:** title+0x4BF8B15 calls title+0x4C039C0; that worker resolves the entity and passes selector 17 plus the boolean to title+0x4EC35B0. title+0x4BF9465 calls title+0x5E8F9C0; this worker sends selector 36 plus the boolean to the same dispatcher. These are distinct selectors under a common entity-property path, not sound commands with a duration or tone parameter.
- **Door transition guard:** door-control worker title+0x4A9DF90 obtains the matching door from title+0x99B8C0, checks state-pointer +0x18 bit 0 and record +0x58 mask 0x40000. In the clear case the float reaches title+0x1ABA480 at title+0x4A9E075. Shut's non-instant path calls the same worker at title+0x4A9DAB8. Open can dispatch there too, or set a bit in a different component if there is no matching door record. The current natives are stateful engine transitions, not evidence that setting an arbitrary angle is harmless on a remote copy.
The common audio-property worker title+0x4EC35B0 rejects null entity or missing component, resolves the component using entity handle +0x9C at title+0x4EC35C6, then dispatches selector/value to title+0x4EC35F0 at title+0x4EC35D8. Success means the property request was dispatched, not that a horn or siren was heard.
