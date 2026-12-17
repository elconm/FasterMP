> Historical note. The [vehicle design](../vehicle-replication-system.md) supersedes this draft. The [server](../../crates/larp-net/src/server.rs) now checks player sequence numbers and seat parents.

# FasterMP vehicle replication redesign

Status: architecture and test gates, not live behavior. Build 93 is the
pre-redesign baseline.

## What FasterMP does now

Protocol 11 player state carries a vehicle model and seat, not a vehicle
instance ID. A remote passenger hunts for the same model within 8 m and keeps
a previous match within 40 m. The player's car, a shared object and a car
created for an NPC driver are separate representations. Losing a match is not
proof of a bad network link. Neither local matching threshold establishes why
the reported ride goes wrong after roughly 200 m.

Player-State relaying uses the reported position for interest, even for a
passenger on a drifting local copy. That can worsen divergence. Unlike Object
relaying, the legacy player-State branch does not check the sending connection
or a server-side sequence before updating interest. While passenger protection
already prevents hard warps and vertical correction, horizontal velocity and
yaw writes can still fight local contacts and suspension. These are code-level
failure paths; no trace yet attributes this particular drive to one of them.

## What the reference projects establish

- MTA:SA syncer (`MTA wiki: SetElementSyncer`):
  one designated vehicle/ped reporter. Client vehicle code (`mtasa-blue: Client/mods/deathmatch/logic/CClientVehicle.cpp#L3476-L3618`)
  excludes local authority from interpolation and corrects pose against the
  actual replica, with bounded extrapolation and separate rotation.
- open.mp vehicle packets (`open.mp: Shared/NetCode/vehicle.hpp`):
  SA:MP-compatible driver, passenger and unoccupied updates are distinct and
  refer to vehicle identity. This does not establish the closed SA:MP
  client's smoothing implementation.
- GTA Connected (`GTA Connected wiki: Element.setSyncer`):
  this project documents why the driver should sync a driven
  car, not a second client adding a relay. This does not establish every IV
  multiplayer project's internals.
- FiveM network IDs (`FiveM docs: scripting-manual/networking/ids/`)
  separate machine-local handles from shared network IDs.
  OneSync (`FiveM docs: scripting-reference/onesync/`) documents
  scope, migration and routing buckets.

## Target contract and migration

1. Allocate one stable server vehicle ID per instance. Retain it across
   parking, boarding, driver changes and scope. Create at most one local
   replica via a generation-fenced spawn ticket; account for late callbacks.
2. The server controls the reciprocal seat map and leases motion authority
   to one client. Prefer the driver, otherwise a stable nearby owner for
   ambient simulation. Validate connection, generation and sequence first.
   Handoff uses a last-good baseline with a bounded readiness window; never
   let two writers publish at once.
3. Use reliable revisions for spawn/retire, seat, owner and discrete changes.
   An occupant names an exact vehicle ID and seat rather than matching a model
   or contributing independent physics. A short motion outage is not an exit.
4. Use sequenced snapshots for time, pose, linear/angular motion and verified
   driving state. Version appearance and damage separately: model, paint,
   mods/livery, lights, doors, wheels, engine and wreck as supported. Test
   native reads and writes on each supported build; don't guess an ABI or
   replay engine explosions onto physical replicas.
5. Derive seated scope from the car's authoritative position, stream the
   vehicle and occupants together, and send a full baseline on join/re-entry.
   Use scoped nearby replication and hysteresis for moving and parked
   traffic including NPC drivers/passengers, not map-wide snapshots.
6. Separate a time-buffered trajectory from engine correction. Bound
   extrapolation and recover from fresh authority state. Never hard-warp
   an occupied car to correct ordinary error. Check sustained error and
   contact effects in engine before adding new steering/transform writes.
7. Negotiate the new capability explicitly; don't let two formats duplicate
   the same car. Enable by cohort/mode and preserve rollback. Keep protocol
   11 behavior live until the new path can pass a real ride.

## Release gates

- Automated: two identical cars, seat swap, loss/reorder, reconnect and old
  generation, driver departure, parked-to-driven, late join without a new
  motion packet, crossing scope twice, and delayed native spawn.
- Replay at least 1 km under low latency and long-haul RTT/jitter/loss, including
  turns, hills, stops and a loss burst. Snapshot receipt must resume; position
  error must converge after link recovery without a growing distance trend.
- In game: driver, passenger and ideally an on-foot observer. Check at 200 m,
  500 m and 1 km, with traffic and two same-model cars. Repeat in Free Roam
  and Story. Check one car per ID, one writer, no spurious reseats or occupied
  warps, and smooth recovery after a missed update.
- Correlate anonymous ID, owner generation, seat revision, sequence, age,
  authority/replica position, yaw residual, local native binding and correction
  outcome. Compare p95 residual and overshoot after loss; count duplicates,
  rebinds and hard warps. First distinguish missing snapshots from fresh
  snapshots with rising error. Aggregate traffic counts alone cannot show that.


## Build 93 sampler baseline

The existing sampler benchmark was run against a synthetic 90-second route
(about 1.35 km of forward travel, alternating bends and periodic braking).
At 225 ms one-way test delay with up to 60 ms timing variation and about 5%
periodic loss, current curved extrapolation measured 0.084 m mean / 0.438 m
max target error on the samples scored by that harness. Straight-line
extrapolation measured 0.056 m mean / 0.251 m max in the same case.
The benchmark supplies the correct state stream and does not run the real
engine; it says nothing about seat binding, scope loss, collisions, ride
quality or the reported 200 m failure. It is not a reason to globally switch
predictors.


## First migration slice

Keep the v11 prefix readable while developing an optional exact seat reference
for registered vehicle objects. An old server strips the new reference; an old
client ignores it. That bridge is not independent capability negotiation and
does not solve identity for cars outside the object registry. Test mixed peers,
including an old client following a new driver's registered car.

To promote a newly driven car, correlate one allocation request to the exact
live local handle and local vehicle lifetime, with duplicate request handling
on the server. Do not match a grant to stock traffic by model/distance.
Observers must transfer an already confirmed driver-car copy to the granted ID
or wait for safe materialization; never run the old puppet spawn and the new
object spawn concurrently. Confirm the next owner has bound the same instance
before migrating. If materialization or lifetime cannot be verified on a runner,
do not change authority based on a guessed native read.


## Street-car enrollment gate

- Mixed version: a legacy server must never receive a new enrollment command
  by default. An incompatible observer needs one replica path, not a delayed
  private driver car plus a shared object. Verify both join orders.
- Start with a world car, not a menu-spawned vehicle. Let the driver be seen
  before and during enrollment and delay the object grant and first motion
  packet independently. Check one car across all three views, passenger seat
  preserved, and no stale grant after exit, destruction or disconnect.
- Repeat with two of the same model side by side, a rejected enrollment or
  capped owner, and a pending native spawn on the observer. Do not retire a
  locally occupied or unverified candidate to make room.
- Verify the origin drives the same existing engine handle after grant.
  After the network tests, run the 1 km driver/passenger route and compare
  both game recordings at 200 m, 500 m and 1 km. Distinguish lost snapshots
  from correct snapshots with excessive position or yaw error.

## Build 94 public regression

In a public drive, the receiver repeatedly saw a driver-seat replica outside
the car, including a 314 m separation. The counterpart flight recorder also
showed positions about 314 m apart while the remote player snapshots were
under 100 ms old. The displayed steering error was old, not proof that the
replica was aligned. A later recovery moved an unoccupied copy around 314 m.
These logs demonstrate a replica continuity fault, not the start of the fault
or proof that its own object datagrams were fresh at that point.

The server regression now demands delivery on the first out-of-range object
sample, before any intervening rider position report, and verifies that a
seat exit stops this exact-car subscription. Unseated observers still follow
the existing range rules. Pending real game drive remains the release test
for the full player experience.

## Build 95 passenger retest: fresh frames, divergent physics

The live passenger recorder observed one exact registered vehicle for 122
samples. Its owner sequence advanced from 119 to 661 over 31.7 seconds.
Replica position error grew from 0.16 m to 490.5 m, with a six-millisecond-old
owner sample at that peak and 84 sub-120 ms samples above 50 m of error. At
one 445 m horizontal separation the replica was about 18 m below the owner
and the owner was travelling at roughly 33 m/s. The seat was still verified
during that part of the ride. This is not evidence of a 300 m server cutoff
or a seat reference being lost first. The logs do not identify the native
collision impulse or road geometry that started the divergence.

A corrective test should cover active owner frames throughout a slope or deck
transition plus physical motion that falls behind while the local passenger
remains seated. Confirm no occupied-car position warp, no second car writer,
no control latch across missing input, and no upward correction across an
unverified large height gap. Validate on the same public route.

## Build 96 engine crash follow-up

The public test client crashed on foot at 01:31:27 UTC, in native game update
code reading through a null table. Six asynchronous vehicle creation calls
had returned in the preceding four seconds; the last two returned about one
second before the fault. The old trace did not record their origins or models.
That temporal connection is not proof of the trigger and does not justify
patching an unclassified game evaluator.

Limit outstanding background vehicle creation to three, space background calls
at least a second apart, and leave room for player and explicit shared spawns
without increasing their old rate. All replica pathways share a cap of eight
in-flight requests and retain existing tickets. Bound local creation records
now include origin, model and prior backlog. This is a load mitigation and
instrumentation change, not a verified repair of the engine fault.

## Build 96 follow-up: smaller gaps, stop-and-surge

During the 01:34–01:35 UTC public ride, passenger cabin diagnostics showed
several 3–19 m residuals. In one sample the local read was zero while the
driver was moving at 34 m/s and the client requested 41 m/s. During catch-up,
the local read reached 42.4 m/s against a 35.6 m/s owner sample. These are
sampled telemetry, not a maximum over the entire run. Another replica logged
a 381.8 m stationary recovery; its event did not identify the car or prove
that the tested cabin suffered that recovery.

The old velocity helper returned zero on a failed read, so a zero in these
logs did not necessarily prove a stopped car. A wake should require a valid
read and sustained evidence of little displacement. Near the desired pose,
reconciliation should taper the added catch-up speed; leave bounded capacity
for a larger confirmed error. Keep the same single physical writer and do
not reposition an occupied vehicle.

## Build 98: verified seated, exact replica stationary

The public passenger ride at 01:45–01:46 UTC used one registered car and one
recorded owner throughout the stall. There were no ownership changes during
the incident. The client remained physically seated; both native velocity
and measured travel were zero for 14 consecutive diagnostic events despite
fresh authoritative motion and requests up to 38.8 m/s. Seven calls to the
physics wake API did not move the replica. Local error reached 463.76 m with
a 28 ms owner frame. This is a confirmed local physical stall, not a
missing packet, mistaken vehicle, steering gain, or a repeat of the earlier
ownership oscillation.

The exact build's generic velocity path can decline to apply a write when
its entity/physics lookup is unavailable. Native dispatch acknowledgement
does not mean the engine applied motion. Diagnose explicit frozen, static,
or scripted halt conditions separately; change such state only for a
verified remote-driven cabin that is actually stalled, outside teleport
and retirement. Keep positional correction disabled for the occupant.
