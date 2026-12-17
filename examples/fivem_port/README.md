# One FiveM script, ported two ways

`/setmeet` (admins) saves a meeting place, `/meet` goes there and `/meetcar` gives you a car.
The guide that walks through it: [Porting from FiveM](../../docs/modding/fivem.md).

| Folder | What it is |
|---|---|
| `original/` | An ordinary FiveM script. In FasterMP it starts and keeps its place, but nobody moves and no car comes: `SetEntityCoords` and `CreateVehicle` aren't there. |
| `quick_port/` | Still a FiveM script. Two calls now go to the [`sixm_bridge`](../sixm_bridge) resource, and the client script is gone. |
| `full_port/` | The same thing as a FasterMP resource. It also takes a player's old car away. |

To try one, copy its folder into your server's `resources/` as `meetup` (and `sixm_bridge` beside
it for the quick port). Then type `refresh` and `start meetup` in the server's console. Run one of them at a time.
