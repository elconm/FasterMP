> Historical note. [Task dispatch](../../mods/sixm/src/native_task_order.rs) retains the native, registry, then entity lock order. This does not explain every stall.

# p11.48 / client build 46

## New watchdog crash

`run-20261210-064623.log` confirms build 45. Rendering stopped near 06:53:55
local time on 10 December 2026, the stall reporter noted 20 seconds without a
frame, and PID 30580 faulted at `2215C35` at 06:54:25. The saved IDA database
confirms this instruction deliberately writes zero to address zero after the
watchdog counts thirty unchanged heartbeats. It is a termination symptom,
not a new entity-pointer read. The watchdog remains enabled.

## Demonstrated lock cycle in an older dump

The available `00000000-0000-0000-0000-000000000000.dmp` is stale: its header is
2026-12-09 15:29:41 UTC / 10 December 01:29:41 local, PID 27752, exception
thread 27032. It must not be presented as a dump of PID 30580 or the allocator
crash. Its exception is also the watchdog at `2215C35`.

Windows SDK CDB recovered all thread stacks from that older dump. An engine
worker, TID `2E9C`, is in the `1EC85FF` list walk, blocked in `4B40` on an
entity lock at `26A8B7BA0`. That captured lock header is `00007AC000000002`:
its owner is TID `7AC0`. The task-setting thread, TID `7AC0`, is in FasterMP's
native call to TASK_GO_STRAIGHT_TO_COORD (`44C5BE0 -> 44E7260`), holding that
entity lock and blocked in `1F7D1B0` on the registry at title+`7612D90`.
The saved contended-header register in `4B40` names `2E9C` as that lock's owner.
These two threads therefore form an actual wait cycle. The title main thread
is waiting for game work to finish.

The original executable's unwind records and disassembly confirm
`1F7D1B9` loads that exact registry address before calling `4B40`. The generic
lock's header owner and recursive count are established by its IDA pseudocode.
This registry is distinct from the script-thread map at `98C1878`.

## Change

FasterMP now privately wraps the host API's invoke function for TASK-namespace
natives. It acquires the native lock first (retaining the host's native-call
serialization), then the task registry, before the handler can acquire entity
locks. It releases in reverse order. This allows the engine registry walker
to finish before a task setter holds an entity lock that the walker needs.
Non-task natives keep their existing dispatch.

The host API table is copied, not changed in place; all FasterMP Mod clones and
resource scripts receive the private table. The exact image name, native
enter/leave signatures and registry getter instruction are checked before
enabling the wrapper. The existing native crash guards remain installed.

When the host catches a native exception without unwinding C++ frames, the
wrapper also restores recursive acquisitions to their incoming depths, leaving
caller-owned depths intact and never releasing a different thread's lock.
Cleanup is bounded for a corrupted counter. It does not fabricate entities,
feed the heartbeat, disable a watchdog branch or bypass an allocator assertion.

## Validation and remaining evidence

All 70 client tests pass. A controlled two-thread regression recreates the
registry-worker/entity-task contention and confirms the worker can finish
before the setter takes the entity. Another test checks abandoned recursive
acquisitions at incoming depths 0, 1 and 3 and verifies task/non-task routing.
The release load-only check verifies wrapper activation, unchanged host invoke
pointer and all seventeen existing mapped title guards.

The new run's full blocked-thread stacks are unavailable, so matching its
watchdog to the older dump's lock cycle remains an inference. The separate
`55AA57A` allocator cookie failure still has no identified originating writer.
Neither its resolution nor end-to-end multiplayer stability is established.

`tools/capture_native_crash.ps1` can wait for the explicitly named local client
and attach the installed Windows SDK CDB once. It captures fresh all-thread
stacks and a minidump before either the allocator cookie trap or watchdog kill,
including the allocator block bytes at the cookie trap. It detaches after a
capture and does not send data elsewhere. The existing stale dump is preserved.
