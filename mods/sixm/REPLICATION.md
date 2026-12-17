# Replication: design

The game has no netcode we can use (its network natives are stubs), so
FasterMP's replication is ours from the ground up. This is its model; every
feature (fights, cars, NPCs) is built on it, not beside it.

## The rules

1. **Everything shared is an entity with one owner.** A player's own ped is
   theirs; a car is its driver's (or its spawner's, or whoever is nearest);
   later, NPCs and props are owned the same way. The owner's game simulates
   the entity for real: physics, animation, AI, health.
2. **Everyone else shows a clone**, driven by the owner's state: where it
   is, how it moves, its health, whether it is ragdolled, what it does.
3. **What you do to an entity you don't own becomes an event to its owner.**
   You punch a player's puppet, shove it, hit it with a car: your game
   notices the hit or the contact on its clone, says so (an **impact**),
   and the clone goes back to following its owner. The owner's game applies
   the impact to the real entity with the game's own damage and physics, so
   it reacts as the game would make it react. The result reaches everyone,
   you included, in the owner's state.
4. **The server routes, checks and scopes.** It passes an impact only to the
   target's owner, only from someone close enough to have done it, at most
   so often; server resources see every impact and may cancel it (as
   FiveM's `weaponDamageEvent`). It passes an entity's state only to
   players near it.
5. **Ownership moves.** The server hands an entity to whoever drives it, to
   the nearest player when its owner leaves or goes far, or to a player who
   asks (getting into it).

This is the model FiveM's OneSync uses, minus what that game's own
netcode did for it: here the clones, the events and their application are
FasterMP's.

## What travels

**State** (unreliable datagrams, 20 Hz, newest wins): per entity, its
place, heading, pitch, roll, velocity (on foot too), health, flags (moving,
jumping, crouching, in a vehicle, driving, dead, **ragdolled**), weapon,
vehicle and seat. A player's ped is the entity with the player's id; a
shared object has its own id (`Datagram::Object`).

**Impacts** (reliable, `ClientMsg::Impact` to the server, `ServerMsg::Impact`
to the owner):

| field | |
|---|---|
| `target` | `player <id>` (their ped) or `object <id>` (a car...) |
| `kind` | `melee`, `bullet`, `vehicle`, `push`, `explosion`, `other` |
| `damage` | health to take off (0: a push only) |
| `weapon` | the weapon's hash, 0 for none |
| `bone` | the bone hit, if the game said (-1 not) |
| `at` | where it landed, in the world |
| `impulse` | reserved (m/s, world axes), 0 for now |
| `ragdoll` | reserved, false for now |

## The game's side

The game already detects every hit and decides every reaction; FasterMP only
carries the game's own decision across.

**Clones** (every entity of someone else's), each tick:
- follow the owner's state ([`puppets`], [`objects`]), DELAY behind;
- **pass on the hits the game gave them**: the game takes health off the
  clone (a buffer, topped up after) and records who did it
  (`HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY`: our ped or our vehicle) and where
  (`GET_PED_LAST_DAMAGE_BONE`); that, with our weapon, is the impact;
- after a hit, **let the local reaction play** (no steering for
  `IMPACT_HOLD`), then follow the owner again: by then the owner's state
  shows the real reaction;
- while the owner's state says **ragdolled**, don't steer (the clone would
  be stood up mid-fall).

**Owned entities** (our ped), for each impact that comes: the game's own
path. `APPLY_DAMAGE_TO_PED(ped, damage, bone, source, false, weapon)`
(handler title+0x4BD88B0, worker +0x4BE15B0) takes the health off, then
builds the game's damage event for the ped with that bone, that weapon
(negative: the game's default, 0x4C9EF866) and the attacker's clone as the
inflictor, and queues it on the ped: the event a ped reacts to (hit
reaction, stagger, knockdown). The result reaches everyone in our state.

## The server's side

- `Impact`: checked (the target exists; the sender is within reach of it:
  12 m on foot, 40 m in or against a vehicle, 300 m for a bullet; at most 30
  a second per sender), shown to resources (`on("impact", fn(from, impact))`,
  returning `false` cancels it), then passed to the target's owner with
  `from`. Deaths credit the last impact's sender, as before.
- **Scope**: a state datagram goes only to the players within `RELEVANT`
  (400 m) of the entity (never back to its owner). A player out of range
  hears of it again when they come near.
- **Rate**: within that, each player has a feed (`larp-net/src/feed.rs`): states
  of things within 60 m come as sent (20 a second), to 150 m ten a second,
  beyond ~7; one that says more than a new place comes at once. Body poses
  come of the nearest 4 players each time, of the next 6 every other time, of
  the next 10 every third; so a player's download stops growing with the crowd.
- Ownership as today for objects; NPCs come in phase C.

## Phases

- **A, the core** (protocol 8): impacts replace `Hit`; the ragdoll flag and
  on-foot velocity in state; scoping; the resources' impact hook; bots that
  send impacts. Headless tests for routing, checks, cancelling, scope.
- **B, fights on it**: the clone's hits with weapon and bone, applied by the
  owner through the game's damage event; no steering while a reaction or a
  ragdoll plays. Checked in the game against bots. Shoves without damage and
  cars against cars come after, from the game's own collision events.
- **C, the world** (protocol 9, `npcs.rs`): NPCs as entities.
  - **Who runs the people:** players within 120 m of each other form a
    group; its earliest player (lowest id) leads. One who walks more than
    180 m from their leader leads their own again
    (`server::populations`, `ServerMsg::Population`).
  - **The leader** shares the people near it (within 90 m, at most 40, not
    in a vehicle, not a mission's): each becomes an `ObjectKind::Ped` object
    with a tag (`ClientMsg::Share`; the leader's game already has the ped, so
    it makes none). Their state goes out ten times a second. An NPC that dies
    (shared for 20 s more), gets into a vehicle or ends up 150 m off is let go.
  - **A follower** turns its own population off (density 0 every frame, its
    own people near the player deleted) and shows clones of the leader's.
    They are puppets by object id: steered along the states, fought like
    anyone, their hits sent as impacts on the object.
  - **The leader's game** applies those impacts to the real NPC through
    `APPLY_DAMAGE_TO_PED`, the attacker's puppet as the source, so the NPC
    reacts as it would to anyone (flees, fights back, falls), and everyone
    sees that.
  - **Ownership:** an NPC whose owner leaves goes to a player within 100 m.
    That player's clone becomes the real ped (events unblocked, set to
    wander). An NPC 200 m from its owner is removed.
  - **Not yet:** traffic (cars with drivers), and people in vehicles.


### Vehicle instance binding (p11 client)

A model hash identifies a type, not a physical vehicle. A passenger without a matching host waits; it does not create a second car and become its driver. A driver also waits when its server-owned, same-model vehicle nearby has not streamed in. p11 has no exact occupant-to-vehicle ID: this latter check can delay a legitimate personal car and cannot identify every handoff.

Vehicle creation requires a complete build-validated vehicle-pool snapshot. Discovery compares both halves of each handle against the snapshot, checks the model and range, and accepts a single eligible new handle only. No nearest-ambient fallback. Discovery is limited to one scan per 40 ms globally and once per 200 ms per request; the separate pre-create snapshot is still limited by the existing 400 ms creation gate. Overlapping same-model search areas wait. An unreadable pre-create snapshot is retried without invoking creation. An ambiguous, failed-call or timed-out **issued** request stays held rather than issuing another for the same live identity/model. Missing replicas are preferable to moving an unrelated car. A unique new same-model ambient spawn can still be indistinguishable without an engine-issued creation token.

Local diagnostic lines (no addresses, coordinates or names) are rate-limited by reason. `vehicle_bind kind=1|2|3 id=N reason=R` refers to player driver / network NPC driver / network shared vehicle. Reasons: 0 unavailable baseline, 1 overlap/limit, 2 ambiguous new handles, 3 discovery timeout, 4 create call unconfirmed, 5 requested model superseded, 6 bound, 7 no authoritative driver/host, 8 ambiguous hosts, 9 declared shared host streaming. `vehicle_window` summarizes a ten-second window: create requests, actual discovery scans, ambiguous matches, timeouts, pre-create deferrals, peak active requests at scan time. These are client observations, not proof of a crash cause.

No vehicle-paint getter/setter (indexed or custom RGB, primary or secondary) is verified in this build's vehicle catalog. p11 does not transport paint. These guards do not claim to synchronize the finish of correctly bound independent replicas.
