> Historical note. The local-only conclusion is obsolete. See [paint and fitted parts](../vehicle-paint-sync.md) for the network paths.

# Vehicle paint sync investigation

FasterMP's current movement packet carries the vehicle model, not its cosmetic state.
A fresh copy can therefore use its own factory paint. This does not involve ped
outfits.

On the local Xbox 1.0.2.1 binary, the candidate labelled GET_VEHICLE_COLOURS
(0x9CD285459F2C40F9) writes two aligned 16-byte records, not two scalar integers.
Do not call it with the FiveM signature. The mod-slot reader (0x5F92584040AFFA8B)
takes a full vehicle GUID and a 32-bit slot hash, and returns one 32-bit item key.
The apparent respray writer (0xA94B764BC661FD57) expects a game-owned container,
not an RGB array. Do not allocate or pass a guessed buffer.

Local diagnostic: F9 paint while in the owner car; F9 paint <player ID> while
their car is bound on the observer. F9 paint @<shared object ID> reads an exact shared vehicle (get the ID from F9 objects) on both clients, even when neither player is driving. Compare the exact same model, in the same
vehicle, before and after a repaint. A missing mod item does not identify factory
paint or prove that a mod kit exists.

No paint data is sent and no cosmetics are changed. Before adding writes, prove a
non-shop method on the exact build and separately verify factory and fitted paint,
including two-tone, return to default, stream-in, and ownership transfer.

References: vehicle-paints-cosmetics-1.0.2.1 static analysis;
paint-and-mods runtime observations.
## Factory and repainted vehicles

Playtest confirmed both cases. The slot-item diagnostic is useful for a fitted
paint item, but an empty slot reports no item, not the colour on the body.

On the same title binary, +0x035E16B0 is an interior branch, not a callable
function. It is gated by flags read from the caller's descriptor, reads shared
context rather than taking a FasterMP vehicle GUID, looks up catalog slot/trait
data, and writes another record. This path does not demonstrate a general
rendered-paint getter. Do not invoke the branch or use the catalog fallback as
the factory colour.

Track the vehicle's resolved appearance, independently of the drivetrain and
ped outfit. For validation, compare one stock vehicle across two clients; then
repaint that same vehicle, restore factory paint, and repeat after streaming
out/in and a driver handoff. Treat unreadable as unknown, never as a colour or
reset request. Keep cosmetics local-only until an instance-specific reader and
non-shop apply path are independently verified.

### Parallel investigation

The renderer's model palette fallback (title +0x0377688B) uses a variant byte
from a render-state object, then resolves a palette row for the material. The
alternative uses an explicit catalog index. The render-state variant is not
a slot-item hash and its address is not a verified vehicle field.

For fitted paint only, the observed normal driving tick dispatches
0xF8D9720AB9633C40, not a shop event, but does not check the rendered result.
The exact title's stub reads a 16-byte vehicle GUID and a 32-bit fitted item
key. It queues work on the target's mod component. Native dispatch alone
does not prove eligibility, paint, or success; a valid GUID does not prove
that component is ready. Do not substitute a base-palette hash or use a
whole-vehicle preset as a paint operation.
The diagnostic also checks 0x219079AB3CB207EC on the identified title.
Its true result shows the fitted-item writer's component is present for this
vehicle, even when no paint slot is occupied. False or missing stays unknown.
This does not show slot compatibility and does not authorize writes.

The factory branch's parent passes appearance context and an entity separately.
Both are associated in the same render job; this does not yet establish a
general GUID-to-appearance lookup. Do not read that byte off the vehicle
pointer or retain any scratch render-state address across frames.
The opt-in F9 report now includes the raw factory selector from the
instance's appearance context under the native lock. Exact title identity
and code signatures must match. Unknown stays unknown. A selector is
not a visible colour or a fitted item; it can remain unchanged during a
repaint if the rendered material uses an override. First validation:
find two stock cars of the same model and visibly different paint, compare
their selectors, then respray just one and verify fitted-slot changes.
There is still no verified palette writer or shared-vehicle paint transport.
## Live Tulip comparison

Public test, private diagnostic client: objects 4627 and 4629, model
3d45e1e69ec09232. Both were visibly different on the user's client at spawn.
Both reported selector 0. Slot readings primary/secondary/third/accent:

- 4627: 7edeed60 f4c66348 5abd7fef 0d8a2752; component confirmed.
- 4629: 2c0a4902 ffb3caf8 1c820c0e a1d84d71; component unknown.

Selector alone is insufficient. Catalog probe native CC9674C536710C5C
takes an item hash and three pointers to 32-bit outputs, returns boolean,
and resolves catalog paint material RGB. Its values are not the full
rendered material or evidence that a target replica accepts the item.
No cash, paint or other write was applied in the live test.
## Successful public one-item readback

At 23:47 UTC the exact-build, disposable-car-only trial verified matching
nonzero fitted kits through the writer's vehicle component lookup, the same
model, both cars bound and locally owned, and a stopped empty target. The
native accepted the other car's primary key. Target @4627 primary readback
changed from 7edeed60 (#1f1f1f) to 4d51534e (#57171e). Its secondary,
third, accent and selector did not change; the donor remained unchanged.
No human visual readback or cross-client replication was verified at this point.

The previous component boolean and slot-flag native were not sufficient
readiness tests for a valid stock car. The trial command is local-only and
hard-coded to these test objects; do not include it in a release. Before
remote data can drive the native, independently verify each incoming item
against the receiving title's catalog (slot + paint trait + matching kit),
in addition to current object authority and model. An item's RGB lookup
alone does not establish which slot it belongs to. Native 40A1B1F0CA052032
returned 0 for known primary, secondary and accent keys; it isn't a slot
validator. Existing slot-item getter compares the item's catalog metadata
field +0x0c. Investigate a bounded read-only validator using that evidence.