# FasterMP | Character animation reverse-engineering

## Status

Static audit of a copied title database using headless idalib plus FasterMP source. The original database was not opened. No game, build, test, Git command, or native call was run for this audit. `title+0x…` denotes an RVA from the examined title image, not a network identifier or an address to reuse across builds. Names from the native catalog identify candidates; **decompile + call site** establishes a static fact, and **runtime verified** would require a later separate test. No runtime validation is claimed.

## What is established

- **The skeleton compose hook is downstream of a pose.** It does not observe or reproduce which clip, layer, task, or blend generated that pose. Protocol 11 explicitly does not enable the dormant raw-bone path for incompatible/unidentified rigs. See [01](01-stack.md).
- **The title has real dictionary lifecycle and clip-time/query routes.** The examined VM wrappers pass integer selectors, not the name pointers assumed by some script APIs. Finding a known clip's time is not the same as discovering all live clips. See [02](02-clips.md).
- **Movement state, scripted playback, combat and scene tasks are different contracts.** We can trace motion-side storage and typed arguments, and distinguish dispatchers for melee, grapple, reaction, scripted playback and scene entry. A dispatched task is not proof that its animation started or that the replica can set its phase. See [03](03-move-network.md)–[05](05-scenes.md).

## Index

1. [Stack, storage, and ordering](01-stack.md)
2. [Clips, dictionaries, and playback queries](02-clips.md)
3. [Move network, gait, and signals](03-move-network.md)
4. [Task-to-animation bridges](04-tasks.md)
5. [Scenes, paired actions, and role binding](05-scenes.md)
6. [Replication design and apply order](06-replication.md)
7. [Open questions and validation](07-validation.md)

## Replication design in brief

Use a versioned per-actor baseline bound to an exact entity generation, owner epoch and compatible content/rig. Send reliable starts, stops, task/state edges, chosen asset IDs where selection is nondeterministic, and transactional role membership for paired scenes. Stream source-timed phase, rate, weights and only the few validated graph parameters that are continuously changing. The local engine should produce the pose through a supported playback recipe. The existing movement, seat and damage systems stay authoritative for world transform, occupant membership and gameplay results. Never ship memory addresses, engine pointers, or local handles. Make unknown content a visible limitation and fall back without guessing.

This is **not** a complete map of every animation. General graphed layer enumeration, exact clip-selection/seek for all task families, procedural reactions, and fully reconstructed paired scene playback remain open. The smallest first usable slice is one exact matched-rig scripted action with confirmed descriptor/load/start/query behavior, then a small movement/reaction subset. Do not enable a universal playback path until those contracts are proven.

Project-local static probe: `target/re/anim_probe.py`. It opens only the local copy, does not auto-analyze, and closes without saving. The Markdown records the reproducible addresses and evidence; raw decompilation is not part of the documentation.

## Second static pass

- [08 | Procedural channels and NPC rigs](08-procedural-and-rigs.md) separates stable inputs and rig bindings from local solver output.
- [02](02-clips.md) now includes a typed candidate and exact stop ABI; the recovered task traversal finds first matches, not a complete weighted layer stack. No general seek function is verified.
- [03](03-move-network.md) records typed gait inputs and inferred selector names where the hash matches an observed branch. A complete content-defined signal map was not recovered.
- [04](04-tasks.md) and [05](05-scenes.md) separate dispatch selectors, selected content and scene query masks. Dispatch success and membership do not prove that clip, phase, role or pose match.
- [06](06-replication.md) now distinguishes exact ABI evidence from runtime-authorized apply calls. [07](07-validation.md) gives reproducible checks to clear those gates without treating a static trace as a successful game test.

## Third static pass

- [01](01-stack.md) identifies a real weighted contributor node and its emitted blend work, not just the final skeleton or the first-match task walker. It does not establish a universal flat layer list.
- [02](02-clips.md) establishes an **absolute normalized entry** and separate rate/relative-offset routes on a verified scripted task. Arbitrary layer seek and weight manipulation are separate and remain gated.
- [04](04-tasks.md) shows how to read a selected melee action ID, and distinguishes it from task dispatch and final clip. [05](05-scenes.md) traces actor/key membership and registration, without equating local tokens or scalar stores to portable group restore.
- [07](07-validation.md) has precise typed query calls and breakpoint arguments for the four areas. No in-game checks ran for this pass.

## Latest static pass: what can and cannot be restored

| Area | Proven | Remaining admission gate |
| --- | --- | --- |
| Clip identity | [01](01-stack.md) gives Type-12 mode-specific lookup, including aliases, and Type-13 multi-sample traversal. Fill, reused pose and other non-samplers do not have a clip at that leaf. | Compare the actual matched parent key and sampled children across compatible builds. An opaque pointer does not supply a portable identity for arbitrary providers. |
| Variant selection | [04](04-tasks.md) distinguishes task state, published descriptor, active child and resolved asset; vehicle exit now has an exact child publication point. | Compare the resolved variant and first actual sample for the controlled family. Do not assume a state, branch fingerprint or RNG seed reproduces the final clip. |
| Two-ped scene | [05](05-scenes.md) traces class-2 binding and separate immediate/deferred class-24 transform requests. The latch and queue mean return from a request is not a pose acknowledgment. | Capture group/role scope and both roles' branch and phase on the first late-join frame. No callable atomic group restore is proven. |
| Seek and weight | [02](02-clips.md) gives typed absolute seek/weight routes and writers which can supersede them. The absolute seek has no direct marker-scan call. | Observe next-tick dispatch and effective weight on the live typed graph. Do not promise no duplicate events or arbitrary-layer seek. |

The concrete [replication contract](06-replication.md) separates streamed, typed presentation from reliable actions and role revisions. [Validation](07-validation.md) records guarded probe arguments and result criteria. No game was run for these updates.
