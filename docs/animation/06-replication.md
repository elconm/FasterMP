# 06 | FasterMP animation replication design

This is a staged design, not a callable engine integration. Only the ABI slices evidenced in [02](02-clips.md)–[05](05-scenes.md) are candidates for a runtime trial. There is currently no verified, safe engine operation to enumerate all active layers, set an arbitrary clip phase, restore the procedural graph, or construct a general two-ped scene.

## Engineering target

Reproduce the engine's chosen action and graph state on a compatible actor, not the sender's raw task pointer and not the action guessed from an input bit. A task/signal path is preferable when it selects the same graph and clip. When local task selection is nondeterministic, send the resolved selection and phase, not just “attack.” Physical reactions can depend on contacts unavailable on the receiver. Don't claim universal equivalence or invent a phase setter to paper over this.

The active path is task approximation: `mods/sixm/src/net.rs:623–636` explicitly disables raw pose playback without rig identity; `mods/sixm/src/combat.rs:139–181,376–392` and `crates/larp-net/src/proto.rs:336–339,407–408` transmit an optional target on the melee edge and handle damage separately. The dormant pose codec samples 151 rotations and five translations (936 bytes before the wire header) every ≥45 ms, assumes 596 shared bones, and drops stale use after 500 ms (`mods/sixm/src/pose.rs:26–39,210–215,261–269,331–389`). That is not live bandwidth. Equal bone count isn't rig compatibility. Don't turn it back on as an automatic fallback.

## Stable, versioned wire model

| Record | Minimum data | Delivery |
| --- | --- | --- |
| Mapping and baseline | Actor or object ID, entity generation, owner epoch, content/rig fingerprint, graph/recipe IDs, graph revision, source tick, initial layer/scene state | Reliable on join, stream-in, handoff and repair |
| Task or graph edge | Per-actor action sequence, transition tick, action/graph-state ID, layer, normalized descriptor values, target ID+generation if relevant, resolved clip choice when the receiver cannot choose deterministically, root-motion policy | Reliable, ordered per authority; idempotent by (epoch, action sequence); explicit end/cancel |
| Paired scene | Scene ID+generation, content asset key and variant, origin/orientation, start tick, immutable role-to-actor map including props/vehicle seats, current authoritative phase at baseline | Reliable prepare/bind/start as a transactional unit, then reliable abort/end; stream phase only |
| Continuous animation | Baseline revision, source tick, activity/presence mask, active layer index, clip selector only when changed/needed, normalized phase/rate/weight, graph-specific floats or flags that are proven inputs | Unreliable/latest-only, initially target 20 Hz while changing and lower cadence when idle; periodic keyframes |
| Gameplay results | Damage/knockdown/constraint history with distinct authority and event IDs | Separate reliable result; never infer one from visual animation playback |

A graph/content fingerprint describes build, model, skeleton hierarchy and bind pose, and the supported asset/ID schema. On the wire, a clip is a dictionary and clip key plus schema version, not a memory address, local handle, inferred name string, or unqualified hash. Reuse `EntityRef`'s player/object distinction (`crates/larp-net/src/proto.rs:146–153`) with generation checks. Continue deriving authoritative sender identity from the connection, as the relay already does (`crates/larp-net/src/server.rs:1431–1433`). Bound layers, field counts, asset IDs, rates, durations, and target relevance; stage capability negotiation without reinterpreting old packets.

## Apply on the receiving game

1. Validate content, rig, entity generation and authority; bind the exact local puppet handle. Load the dictionary before starting the action. The static route is `REQUEST_ANIM_DICT(u32 selector)` → wait for `HAS_ANIM_DICT_LOADED(u32 selector)` → release with `REMOVE_ANIM_DICT(u32 selector)` after the last ref. The handlers are `title+0x4469DE0/0x4469400/0x4469C50`; that is a statically recovered contract, not a tested FasterMP wrapper.
2. Use only a per-family recipe with a tested constructor and post-conditions. Candidates: a known locomotion task plus the typed gait/signal surface in [03](03-move-network.md); direct scripted playback through `title+0x44C15B0` once the descriptor has a proven full layout; the scene transaction in [05](05-scenes.md) only after create/bind/start/phase are identified. Do not call the descriptor wrapper with a guessed struct or conflate motion-state commands with full graph serialization.
3. Verify the result with `IS_ENTITY_PLAYING_ANIM(entity_guid, u32 selector_a, u32 selector_b, u32 mode)` and `_GET_ENTITY_ANIM_CURRENT_TIME(entity_guid, u32 selector_a, u32 selector_b)` only after identifying the selector order and time units on each supported family. The observed handler widths are established in [02](02-clips.md). Verify that a stable clip is active before making phase corrections. Where a setter isn't established, restart at an acknowledged action edge or remain on the current safe approximation; no arbitrary mid-clip memory writes.
4. Play state at the render clock using the source tick and a monotonic jitter buffer. Interpolate scalars within one revision and circle-aware phase within one known looping clip; do not blend across task, owner, rig or scene revisions. Apply each visual event once, even after resend or late join. Hold or decay stale channels rather than simulating a gameplay action on extrapolated input.
5. One writer owns each presentation channel. Owner movement/seat streams remain authoritative for world pose; use clips in-place or gate their world translation so root motion isn't counted twice. Remote playback must not inflict damage, pick a new victim, change seat ownership, or push authoritative objects. If an engine task cannot be made presentation-only, it is not yet a supported remote recipe.

Launch with a declared subset: matched idle/walk/run transitions, then one scripted clip, followed by a matched hit reaction, paired scene, vehicle seat and ambient scenario family as evidence allows. Compare source and receiver clip/layer IDs, circular phase error, activation/completion events and root displacement, not just screenshots. See [07](07-validation.md).

## Receiver contract by operation

The table distinguishes a recovered script ABI from a **usable replicated apply call**. Static success only earns a guarded tracing trial when gameplay state or task ownership can change.

| Operation | Native or engine call and input layout | Admission |
| --- | --- | --- |
| Load/release a known clip dictionary | `REQUEST_ANIM_DICT(u32 dictionarySelector)` `title+0x4469DE0`; `HAS_ANIM_DICT_LOADED(u32 dictionarySelector)` `title+0x4469400` → bool; `REMOVE_ANIM_DICT(u32 dictionarySelector)` `title+0x4469C50` | Use a verified content registry key. Acquire before starting; share refs across actors, release once all scheduled actions stop. |
| Query a selected clip | `_GET_ENTITY_ANIM_CURRENT_TIME(guid16, u32 dictionarySelector, u32 clipSelector)` `title+0x3C09840`. `IS_ENTITY_PLAYING_ANIM(guid16, u32 dictionarySelector, u32 clipSelector, u32 mode)` `title+0x3C0E3E0`, tested in code by a mode bit. | Check playing first: zero on the phase query can mean no match or genuine phase zero. Query candidate/mode paths only as established in [02](02-clips.md). |
| Ground locomotion | `SET_PED_DESIRED_MOVE_BLEND_RATIO(guid16, f32 desired)` `title+0x44C3900`. `GET_PED_CURRENT_MOVE_BLEND_RATIO(guid16, out_f32*, out_f32*)` `title+0x4BCC240` returns bool separately. Verified task wrappers in `mods/sixm/src/world.rs:288–291,602–605` still own movement/aim behavior until the supported states are demonstrated. | One movement recipe may own the layer at a time. These values do not write arbitrary graph signals. Test same-build rig-specific pacing and 90° strafing separately. |
| Force a motion state | `FORCE_PED_MOTION_STATE` `title+0x4BCA100`: GUID at VM +0, selector u32 +0x10, +0x18 unused by this handler, u32 +0x20, bool +0x28. `TASK_FORCE_MOTION_STATE` `title+0x44C5950`: GUID, u32, bool with VM offsets +0/+0x10/+0x18. | A forced transition is not a per-tick sync function. Allow only a proven state family and recipe. Script VM slots are offsets, not a guessed C prototype. |
| Direct scripted clip / seek / stop | Known entry `PLAY_ENTITY_SCRIPTED_ANIM` `title+0x44C15B0`: GUID and descriptor pointer, then `title+0x44F2930` and constructor `title+0x4A4E870`. See [04](04-tasks.md). No general seek native is verified. | No universal invocation from a raw network record. Every descriptor is rebuilt locally from a validated recipe, never deserialized as a memory structure. If seek/stop/weight are unavailable for a family, do not present it as exact. |
| Stop a known clip | `STOP_ANIM_TASK` `title+0x44C41A0` → `title+0x44EC5A0`; `STOP_ENTITY_ANIM` `title+0x3C17410` → `title+0x3C22710`. Each takes `(guid16, u32 dictionary, u32 clip, f32 stopBlend)`. | Pair matching is proven. Duration/units and first-stop timing need runtime validation. Never stop a replacement action based on a stale epoch/revision. |
| Paired task/scene | `TASK_ENTER_ANIM_SCENE` `title+0x44C4C90`: GUID and descriptor into `title+0x44E98B0`. `IS_ENTITY_PLAYING_ANIM_SCENE` `title+0x3C0E450`: GUID at VM +0, u32 +0x10, second GUID +0x18, into `title+0x162C1A0`. The u32 is a task-family mask, not a role ID. Grapple setup uses a distinct path. | A local return value is not the wire scene ID. Don't start any role until the descriptor path, role bindings, transforms and shared phase are proven. Consume vehicle seat revision; don't author occupancy from visual playback. |

### Layer and procedural records

- **Loop baseline:** layer-slot identity is content-defined only after a proven mapping. Add loop counter or unwrapped normalized phase when the source exposes it. Interpolate a short phase correction only within the same asset, slot, rig, mode and revision. Chronological reliable edges dominate later arriving old continuous samples. Never seek by writing raw guessed state.
- **IK/look/facial/props:** replicate the stable target intent and optional ordered event, not all resulting bones. Use source-time target trajectories only for channels with a compatible verified solver. A target that can't be resolved locally falls back to neutral, without driving animation physics or mutating another entity.
- **Ragdoll/reaction:** a trustworthy owner sends authoritative begin/end plus causative event ID and minimal anchor; clients must not simulate a second authoritative contact. If donor and observer ragdoll diverge, a compatible ragdoll checkpoint/visual fallback is a separately proved feature, not optional undocumented arbitrary bone writes.
- **Cloth/hair:** only share approved high-level inputs unless solver state and lifetime are known. Keep as cosmetic/local when exact replication would require unavailable state; do not describe it as deterministic. See [08](08-procedural-and-rigs.md).
- **NPC rigs:** use a per-model capability map tied to actual skeleton layout and content. Allow graph/clip playback through the compatible native path without requiring identical bone indices. Any pose-based fallback is opt-in for demonstrated rig mappings; never key it only on the 596 count.

### Reliability, size and recovery

The server orders reliable lifecycle/task records per actor, scene and owner epoch. For an unreliable record, admit only the newest compatible state at the current baseline or buffer briefly by revision until its reliable predecessor arrives; unknown IDs trigger one rate-limited refresh, not repeated local task creation. A late join gets current anchors, layer states, action/scene cursor and ownership rather than replaying old damage or every historical event. A rough two-layer sample of 16 B identity/tick plus 2 × 10 B quantized layer values is 36 B or 720 B/s at 20 Hz before transport and parameter masks. Persistent profiles can add data, but measure packet sizes and relevance before budgeting against raw-pose transport.

**Scripted-clip correction after the binding trace:** The two selector fields in the nested scripted descriptor are now traced to the exact binder ([02](02-clips.md)). Use source selection only after the requested pair matches a resolved active clip. A downstream helper adds a scalar to phase multiplied by duration; that is not evidence for a generic absolute normalized seek. Keep late-join exactness for such a clip behind the verified constructor and seek gates; otherwise label the fallback explicitly.

### Third-pass implementation decision

The verified scoped scripted-task sequence is now *bind, identify the active exact clip, then absolute normalized seek* via `title+0x17F1A90`; rate uses `title+0x13EFF20`. Only use a live task of the verified type, on its proven thread/lifetime boundary. See [02](02-clips.md) and the exact probes in [07](07-validation.md). This supports a concrete candidate late-join path for a single verified scripted action after validation, not arbitrary graph clips. Don't publish or apply raw task pointers or generic parameter-bank offsets.

Capture the resolved melee **action key** and its tick separately from the clip pair. Only use a task override after an observed request-key → selected-action match in that family, context and rig. If it does not reproduce the same branch, the reliable event must carry both action and independently proven used clip/phase rather than infer it from a flag or assume a shared random seed. Paired scenes now have a scene-local participant map and resolved task registration, but no verified group origin/branch/timeline restore. Preserve admission and seat authority; do not fake an exact late join by restarting both actors.

**Scoped weight application:** the weighted node's verified virtual +0xB8 route takes this pointer, signed child slot and f32 source weight in RCX, EDX and XMM2 respectively. See the per-type targets in [02](02-clips.md). Only use an audited live node at a proven write phase. Source weight does not determine the effective pose if masks, fallback, weight-rate, additive order or another leaf is involved.

### Provenance and writer ownership

Do not make a raw graph snapshot the wire contract. Capture producing nodes and distinguish five cases: a verified stable asset selector pair, a pair scoped to verified context, multiple sampled children, an inherited/cached pose, and synthetic/no clip. A layer's displayed result is not always one resource, one cursor or one weight. Do not invent an ID for a no-clip input and do not serialize resource or task pointers.

- **Continuous:** for a supported typed lane, send ordered source tick and revision, admitted local recipe/asset identity, normalized phase or verified resource-time units, and explicitly distinguish source weight, weight rate and clip rate. On the receiver consume the relevant graph parameter at its proven write boundary, then sample actual output on the target tick. Do not set an independent rate each frame if the game owns a marker-driven rate controller; disable exact replay for that recipe until the writer order is established. Weight job coefficients are readbacks, not authoritative commands.
- **Reliable:** task/branch identity changes, verified resolved selection for action families, scene instance/actor/role bindings and their generations, and gameplay events each carry their own revision. Do not resend historic gameplay events as part of a seek or join. A scene baseline is applied only if the receiver has both role bindings, scene content, origin, matching branch, and a verified functioning phase recipe. If any is missing, do not advertise exact paired restoration.
- **Readback:** record requested and actually sampled identity separately; compare the first evaluation and following two evaluations for phase, rate, source and effective weight, marker dispatches, and actor poses. Reject the recipe if its selected branch differs, a native writer overrides a promised constant, or an event is duplicated. See [clip evidence](02-clips.md), [role/transform evidence](05-scenes.md) and [validation probes](07-validation.md).


## Since build 173: the game works out muscles and clothes

A person's skeleton has ~560 shared bones and ~300 for what is worn. An
animation sets ~80 to 130 of them. The title works out the rest (turn, place
and size) from those in the job at `title+0x48B3530`, about six runs per body
and frame, then builds the skeleton (`title+0x4DA5740`). Nothing changes the
pose data in between (111 runs captured, 2026-12-12).

- A bone with no value before the job and one after it is *driven*. `pose.rs`
  learns which those are per rig, live, and never sends or writes them.
- The bones an animation moves all fit in one pose packet, every time.
- The receiver writes them into the puppet's pose data before the job, so its
  own game works out the muscles and clothes for the pose shown.
- Pose data: each bone has 12 bytes in the map (u16 offsets of place, turn and
  size, in 4-byte units; the top bit means no room for that value). All ones
  in the data means no value: the rest pose is used.

Before this, driven bones were sent as turns only. The puppet kept its own
places and sizes for them, and bodies and shirts tore. Measured with a mirror
bot over all 856 drawn bones: 0.9 cm off on average standing, 1 cm moving.
