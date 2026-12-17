# Porting from FiveM

FasterMP runs FiveM resources as they are, as long as they only use what FasterMP has.
Most Lua works: threads, events, commands, timers, saved values and web pages.
The original game-changing natives are not interchangeable with FasterMP's APIs.
This page shows how to find what your script needs and adapt it. The
[script reference](reference.md) lists the compatibility calls and their limits.

FasterMP doesn't connect to FiveM. The script stays under its own licence, so
check that you may change it, and credit its author.

## 1. Try it first

1. Put the folder in your server's `resources/`, under the name its author gave it.
2. In the server's console type `refresh`, then `start <name>`.
3. Read the server's console. If a server script needs something FasterMP hasn't
   got, one line names all of it:
   `[name] its server scripts use what sixm doesn't have: ...`
4. Join, and press F9. The client scripts have a line of their own there:
   `[name] uses what sixm doesn't have: CreateVehicle, SetEntityCoords, ...`

No such lines? It may already work: try it. Otherwise look each name up in the
tables below.

Before you start, some scripts won't work whatever you do:

| It needs | Today |
|---|---|
| ESX, QBCore, ox_lib | not possible |
| A database (oxmysql, mysql-async) | not possible; small data can go in `SetResourceKvp` |
| `PerformHttpRequest`, so Discord webhooks | always fails |
| JavaScript or C# scripts | not run, only Lua |
| `stream/` (its own cars, clothes, maps) | only texture files (`.ztd`) are sent, and replace the game's own of the same name; the rest are not loaded |
| `@other/file.lua` in the manifest | not loaded; copy the file in |
| A `ui_page` on the web | only pages in the resource itself |
| More than 1,024 threads or timeouts waiting at once in one resource | refused: "too many timers at once"; the thread that hit it ends |

## 2. What works as it is

| | |
|---|---|
| Threads and time | `CreateThread`, `Wait`, `SetTimeout`, `Citizen.Await`, promises |
| Events | `AddEventHandler`, `RegisterNetEvent`, `TriggerEvent`, `TriggerServerEvent`, `TriggerClientEvent`, `CancelEvent` |
| Commands and keys | `RegisterCommand`, `ExecuteCommand`, `RegisterKeyMapping` (keyboard) |
| Players | `GetPlayers`, `GetPlayerName`, `GetPlayerIdentifiers` (`license:`, and `fluxer:` for a player signed in with Fluxer), `DropPlayer`, `IsPlayerAceAllowed` (true for FasterMP admins) |
| Exports | `exports("name", fn)` and `exports.other:name(...)` between resources on the same side: server to server, and game to game. Never across the network. See `exports` in the [reference](reference.md) |
| Saved data | `SetResourceKvp` and the rest of it, `LoadResourceFile`, `SaveResourceFile` on the server |
| Settings | `GetConvar`, `GetConvarInt`, `GetConvarFloat`, `GetConvarBool`: the host's `[convars]` (server only) and `[convars_players]` (players too) tables in `server.toml` |
| Pages | `SendNUIMessage`, `RegisterNUICallback`, `SetNuiFocus`, jQuery |
| Text | `chat:addMessage`; `chat:addSuggestion`, `chat:removeSuggestion` and `chat:clear` for the chat box ([reference](reference.md#bundled-resource-events)); help text and notifications come as FasterMP notices |
| Looking at the game | `GetEntityCoords`, `GetEntityHeading`, `GetEntitySpeed`, `GetEntityHealth`, `GetEntityMaxHealth`, `GetPedMaxHealth`, `GetEntityModel`, `GetVehiclePedIsIn`, `GetPedInVehicleSeat`, `IsPedInAnyVehicle`, shape tests and their like |
| A shared car's ID | `VehToNet`, `NetworkGetNetworkIdFromEntity` and `NetToVeh`, `NetworkGetEntityFromNetworkId`: the object ID the server uses, and back. 0 for a street car or one not bound here |

Some answers are fixed: `GetPlayerEndpoint` is empty, a
car's plate is empty. `DrawText` does nothing: use a page or a notice.
`GetConvar` and its kin read the host's `[convars]` and `[convars_players]`
tables in `server.toml`
([settings for scripts](../hosting/server-toml.md#settings-for-scripts-convars)),
and give your default for a name the host did not set. A script in the game
sees only `[convars_players]`: a name from `[convars]` gives your default there. `SetConvar` is ignored.

## 3. What to use instead

| FiveM | FasterMP |
|---|---|
| `SetEntityCoords(PlayerPedId(), ...)` | `teleport.to(x, y, z)` in the game |
| `RequestIpl`, `RemoveIpl`, `IsIplActive` | `map.load(name)`, `map.unload(name)`, `map.loaded(name)` in the game |
| `CreateVehicle` + `TaskWarpPedIntoVehicle` | `spawn_car(player, model)` on the server: it comes in front of them, and everyone sees it |
| `SetPedIntoVehicle(PlayerPedId(), vehicle, seat)` | `seat.put(car, seat)` in the game: seats are numbered as in FiveM (`-1` the driver), it waits for the car and tries for 20 s |
| `TaskLeaveVehicle(PlayerPedId(), vehicle, 0)` | `seat.leave()` in the game: your own player, out of the car they sit in, the game's own way |
| `DeleteEntity(vehicle)` | `remove_object(car)` on the server |
| `RemoveWeaponFromPed(PlayerPedId(), weapon)` | `weapon.remove(hash)` in the game, for your own player, on foot; `take_weapon(id, hash)` on the server, for any player, with the bundled weapons resource |
| `SetPlayerModel` | `skin.set(model)` in the game |
| `SetPedAmmo`, `AddAmmoToPed` | `ammo.fill(amount)` in the game, for the weapon in the player's hands |
| `GetAmmoInPedWeapon` | `ammo.count()` in the game, for the weapon in the player's hands |
| `SetPlayerRoutingBucket` | `set_zone(player, n)` on the server |
| `weaponDamageEvent` + `CancelEvent` | `on("impact", ...)` and return `false` |
| `IsControlJustPressed` | `input.pressed("e")` in the game, or `RegisterKeyMapping` |
| `DrawText`, `AddTextEntry` | `ui.show`, `ui.notify`, or a page |
| `GiveWeaponToPed`, `SetEntityHealth`, `SetPedComponentVariation`, `AddBlipForCoord`, `CreatePed`, `CreateObject` | nothing yet |

**Models are different.** This is another game: `sultan` isn't in it, and
hashes are 64 bits. Take one from the [`car`](../../apps/sixm-server/resources/car/server.luau)
resource's list.

**Places are different too.** A coordinate from Los Santos means nothing here.
Every saved position in the script needs a new one.

## 4. Port one: the meeting place

The folder [`examples/fivem_port`](../../examples/fivem_port) has a small FiveM
script in [`original/`](../../examples/fivem_port/original). `/setmeet` saves a
place, `/meet` goes there, `/meetcar` gives you a car. Start it, and FasterMP runs
it and saves the place. But `SetEntityCoords` and `CreateVehicle` aren't there,
so nobody moves and no car comes.

### The quick way: keep the script, change two lines

A FiveM **server** script can send an event to the other resources on its
server. [`examples/sixm_bridge`](../../examples/sixm_bridge) is a FasterMP resource
that listens, and does what the script can't. Copy it into `resources/`.

```diff
-    TriggerClientEvent('meetup:go', source, json.decode(saved))
+    local at = json.decode(saved)
+    TriggerEvent('sixm_bridge:teleport', source, at.x, at.y, at.z)
```
```diff
-    TriggerClientEvent('meetup:car', source, 'sultan')
+    TriggerEvent('sixm_bridge:car', source, '3d45e1e69ec09232')
```

The client script only moved people and made cars, so it can go. Everything
else stays as its author wrote it. That is
[`quick_port/`](../../examples/fivem_port/quick_port).

| The bridge's event | |
|---|---|
| `sixm_bridge:teleport` `(player, x, y, z)` | moves a player |
| `sixm_bridge:car` `(player, model)` | a car in front of them |
| `sixm_bridge:car_made` `(player, car)` | comes back when it's there; `car` is nil if it failed |
| `sixm_bridge:remove_car` `(car)` | takes it away |

Add your own to it the same way, for anything FasterMP's scripts can do. Players
can't send these events, only scripts on your server can.

### The full way: a FasterMP resource

Choose this when most of the script has to change anyway, or when you want
`ui`, `input` or `impact`. This is how the pieces map:

| FiveM | FasterMP |
|---|---|
| `fxmanifest.lua` | `resource.toml` |
| `RegisterCommand(name, fn, true)` | `register_command(name, fn, { restricted = true })` |
| `TriggerClientEvent(name, player, ...)` | `net.emit(player, name, ...)` |
| `TriggerServerEvent(name, ...)` | `net.emit(name, ...)` |
| `RegisterNetEvent(name, fn)`, using `source` | `net.on(name, fn)`; on the server `fn`'s first argument is the player |
| `AddEventHandler` / `TriggerEvent` | `on` / `emit` |
| `CreateThread` with `Wait(ms)` | `set_interval(ms, fn)` |
| `CreateThread` with `Wait(0)` | `on("tick", fn)` in the game |
| `SetResourceKvp` / `GetResourceKvpString` | `store.set` / `store.get`, tables too |
| `playerJoining` / `playerDropped` | `player_joined(p)` / `player_left(p)` |
| `GetEntityCoords(GetPlayerPed(id))` | `player(id).pos` |

Put a `resource.toml` in the folder and FasterMP reads it as its own, even if an
`fxmanifest.lua` is still there. The result is
[`full_port/`](../../examples/fivem_port/full_port), which also takes a
player's old car away when they ask for a new one.

Keep the checks on the server. `/setmeet` is `restricted`, so only admins can
use it, and the server reads where the admin stands instead of asking their game.

## 5. Before you share it

- Start it and read the server's console and F9 once more: no missing functions, no errors.
- Join with a second person. Some things only break with two.
- `restart` it while people are in. Cars and pages should not stay behind.
- Name the original author and licence in your README.

Server resource database: MySQL query/single/scalar/insert/update/prepare/rawExecute/transaction, Async and Sync aliases, MySQL.ready and exports.oxmysql. See [database limits](database.md). These names alone do not implement ESX or QBCore.
