# Player appearance: model, inventory and visual variants

Protocol 11 clothing item hashes are not proof of visual equality: the p11.82 playtest reported matching inventory items while shirt style, pattern and hair differed between a player and their replica. An inventory worn check is not a screenshot comparison.

## Read-only candidate (current title only)

- Native hash `C876053467457493`: wrapper RVA `0x3E855A0`, worker RVA `0x3EB2130`. The wrapper reads **16 bytes from the start of the argument block** with `vmovups xmm0,[rax]`, stores them in an aligned local, and passes that local by address to the worker. The worker uses all four 32-bit lanes to reconstruct the two halves of the GUID; it calls the known ped lookup at `0x526E340`. Supply the full ped GUID using the existing GUID argument encoder, **not** a position vector, a single integer, or a pointer passed in place of the GUID. The local TSV's `v` is a register/block-copy heuristic, not evidence of XYZ semantics. The worker writes a 32-bit value and the wrapper zero-extends it in the return slot.
- The worker rejects missing ped or absent appearance data. On its supported branch it returns the first 32-bit value of a descriptor selected by `0x3997EA0` at index zero; it also yields zero for a disallowed descriptor type. In CLONE_PED the worker at `0x1E703F0` uses that same selector in one branch but copies **12 bytes**, and other branches use different suppliers. This is a candidate visual descriptor key, not a proven outfit ID or complete serialization. Zero means no usable observation here.
- Do not substitute `_GET_PERSCHAR_OUTFIT` or `_SET_PERSCHAR_OUTFIT`. They take a persistent-character registry key, not a dynamic ped GUID. Their per-model preset lookup (`0xDDDF80`) does not establish an equivalent setter for a live replica. No dynamic-ped capture/apply pair was verified; do not send an opaque descriptor, pointer, memory image, or guess a write.

A further read-only lead: the caller at `0x33AB1C8` copies a 12-byte descriptor returned by `0x3997EA0`; its downstream path reaches `0x19E4E60`. Another caller at `0x1AAB763` checks the low nibble of descriptor byte 8 and uses the word at offset 4 as a lookup key. This points to a type-tagged descriptor, not a single shader colour, and does not prove a script-level dynamic-ped setter.

## Minimal two-client check

1. On identical builds, record each owner's model, sorted equipped item hashes and the candidate read from their **own ped**. Read the corresponding replica on the observer and capture both views. Distinguish an unavailable native from a returned zero.
2. Keep the same model; change just the shirt style/colour, then just hair, then restore. Compare owner and observer after streaming settles. Repeat with a model selected from the ped menu and again after streaming out/in. Check both directions.
3. A stable nonzero difference tracking the mismatch suggests a useful key, not a verified setter. A constant or zero despite visibly different looks rules it out as a complete representation. Only test a setter once its arguments, supported models and validation are independently established; verify by both readback **and visuals** before enabling it.

## Equipped named variants (build 81)

The inventory dressing descriptor actually uses the hash of "base" when no variant is supplied. The active worn-item records can expose a named variant. FasterMP now sends only an item hash and named-variant hash tied to the full model ID, not the record itself. The receiver requires source item membership and checks the item and variant against its local catalog before constructing the game's normal descriptor. A later active-record read verifies the result. This does not validate a full dynamic-ped preset setter, serialization for hair, or identical in-game visuals.

## Verified dynamic item path (current title, later trace)

This path is independent of the index-zero clone descriptor above. The wearing query at RVA 0x3EA03D0 checks two separate tables. In the second, 0x8746B0 iterates active records in blocks of three, with 40 bytes per slot, matching the item hash at record+0x50. The title's own two-key availability check at 0x105C3C0 takes (ped, item, optional secondary key); it compares that secondary key at record+0x3C. The first wearing branch at 0x3997FC0 uses another layout and is not evidence that +0x3C applies to it.

The constructor at 0x1A67930 takes (out, item, context, secondary key). For supported items, supplying zero substitutes JOAAT("base") = 0x44E21C90. The catalog validator at 0x3E47940 checks the secondary key against this item's 0xB8-stride named definitions, following catalog parents. The wearing worker derives context from the current ped model metadata via 0x2799490 (returns 0 or 1). Capturing the active record key AND validating it against this model/item catalog allows value-only replication; no stand-in palette, local pointer, packed flag or opaque record is replicated. Equality here means item/key readback, not pixel equality or coverage of all hair/texture palettes. Verify both screens and both directions for each affected model.
## Named model presets and confirmed worn items (build 82)

The tested CREATE_PED wrapper and the clone worker put the appearance selector in the same spawn request field. When the actual owner uses a named, non-indexed type-4 preset, the sender checks it against that owner's model catalog. The receiver regenerates the selector through its own model catalog, then passes the value in the native's inline selector slots. No pointer or remote descriptor is serialized. Unsupported or unreadable types stay on the engine's normal path instead of being treated as a different named outfit.

The inventory can be empty even on a dressed ped. Confirmed rendered clothing records are now considered alongside equipped inventory, but membership still requires the game's wearing check. Buying or carrying a piece alone does not qualify it. Test presets and equipped purchases separately on two clients; the binary and loopback checks do not establish visual equality.


## Confirmed unequip with an unavailable inventory (build 84)

The owner checks the exact formerly advertised item in both game appearance tables. An unreadable ped, wrong model, unavailable catalog entry or incomplete table is unknown, not absent. Two successive missing observations on the same character confirm removal. The existing reconciler removes previously managed items from the remote replica. This does not infer what should happen to an untracked decoration supplied by the model's base appearance.

For a live regression, stay on the same model and equip glasses. Once both clients can see them, remove them and check the observer without respawning. Then re-equip them, and separately try a fresh observer join while the owner is not wearing them. The latter checks for untracked model defaults and is not covered by the confirmed-unequip fix.


## Ordinary wardrobe items without a named variant (build 86)

The renderer can confirm that an ordinary item is worn without exposing a portable named colour. Membership is sent independently; an unknown colour is not reported as the owner's base variant. An unapplied item can use the receiver's locally validated base variant in the correct model context. Group-parent records are not sent as ordinary wearables, and an untracked model-default garment is not removed solely because it is absent from inventory.

To compare mismatches, use F9 `outfit` on the owner and `outfit <id>` on the observer while the player is nearby. This reads inventory, ordinary rendered items, and two candidate hair properties separately. If the visual hair colour differs, compare while keeping model and cut fixed and varying dye alone. The hair properties are read-only; a matching key does not establish matching rendered dye.
