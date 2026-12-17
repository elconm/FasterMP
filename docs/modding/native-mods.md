# Native mods

A native mod is a DLL that runs inside the game. It can call the game's own
functions, called **natives**: make cars, mark the map, change the weather,
read anything about a person or a car. FasterMP itself is one.

**Read this first.**
- A server can't send one. Each player puts the DLL in their own mods folder.
  For something everyone gets by joining, make a [resource](README.md).
- It has the same power as any program you run. Only install mods from people
  you trust, and show your source when you share yours.
- A wrong native argument can crash the game. That is normal while you try
  things: start it again.
- FasterMP doesn't know what your mod makes. A car you create is in your game only;
  for one that everyone sees, use `spawn_car` in a resource.

## Build the example

[`examples/native_mod`](../../examples/native_mod) has a menu (F6) that marks
the map, makes a car and takes you back to a saved place, all with natives.

You need Windows, [Rust](https://rustup.rs) and the Visual Studio C++ build
tools. From the repository:

```
cd examples/native_mod
cargo build --release
```

Copy `target/release/example_native_mod.dll` into your Larp mods folder, beside
`sixm.dll`, and start Larp with mods on. In the world, press F6.

**Runners without a native-mod loader of their own** (VODKA, for one) start only
`sixm.dll` from the mods folder. Put your mod in a folder called `sixm-mods` beside
`sixm.dll` instead (`mods\sixm-mods\example_native_mod.dll`): FasterMP loads every DLL
there after itself, and reloads one when you copy a new build over it. A mod in
`sixm-mods` is loaded by FasterMP under any runner, so keep each mod in one place only.

**You don't have to restart the game after a change.** Build again, copy the
DLL over the old one, and Larp loads the new one within a second or so.

For your own mod, copy the folder and change the name in `Cargo.toml` and in
`larp_mod!`. Point the `larp-mod-api` path at your copy of this repository.

## How a mod is built up

```rust
use larp_mod_api::{Mod, game, larp_mod, vk};

larp_mod!("my-mod", main);

fn main(m: Mod) {
    let t = m.clone();
    m.on_tick(move || {
        // Once a frame, on the game's thread.
        if t.key_pressed(vk::F7)
            && let Some(me) = game::player_ped(&t)
            && let Some(at) = game::coords(&t, me)
        {
            t.notify(&format!("{:.0} {:.0} {:.0}", at.x, at.y, at.z), 3000);
        }
    });
}
```

| | |
|---|---|
| `on_tick(fn)` | runs each frame; natives work here |
| `on_command(name, fn)`, `reply(text)` | `mod <name>` in the console; natives work here too |
| `on_unload(fn)` | before your DLL is swapped or removed: stop your threads, take back what you changed. Natives work here too |
| `call(hash, &Args)` | calls a native |
| `menu::Menu` | a menu for keyboard and pad: buttons, switches, numbers, submenus |
| `notify`, `show_panel`, `hide_panel` | text on the screen |
| `key_pressed`, `key_down`, `pad`, `capture_input` | keys and the pad |
| `data_dir`, `store::Store` | saved settings |
| `log` | a line in Larp's log |

C and C++ have the same functions in
[`include/larp_mod.h`](../../crates/larp-mod-api/include/larp_mod.h). The rest
of the API is in the [mod API's README](../../crates/larp-mod-api/README.md).

Keys in use: F3 (spawn menu), F8 (servers), F9 (console), F10 (Larp), and the backtick (player list).

## Natives

This build of the game has 6,817. Where to look:

| | |
|---|---|
| [**TESTED.md**](../../crates/larp-mod-api/natives/reference/TESTED.md) | the ones we have used in the game, with what they really do. Start here |
| [The reference](../../crates/larp-mod-api/natives/reference/README.md) | all of them, by kind. `ours`: we looked at it. `db`: the community's name and arguments, not checked here. `stub`: does nothing in this build |
| [`world.rs`](../../mods/sixm/src/world.rs) | how FasterMP calls the harder ones |

There are three ways to call one:

```rust
game::coords(&m, entity)                              // a helper, for the common ones
script::entity::get_entity_coords(&m, entity, true)   // typed, for every native with a name
m.call(natives::GET_ENTITY_COORDS, &Args::new().guid(entity).bool(true))  // by hash, for any
```

Each gives `None` if the call couldn't be made.

### Try one before you write code

In the F9 console:

```
mod call PLAYER_PED_ID
mod call GET_CLOCK_HOURS
mod call GET_ENTITY_COORDS g:<low>,<high> b:1
```

| | |
|---|---|
| `i:5` | a whole number |
| `f:1.5` | a number with a point |
| `b:1` | true or false |
| `u:0x3d45e1e69ec09232` | 64 bits, such as a model's hash |
| `h:0x54A69840` | 32 bits, such as a weather's hash |
| `g:<low>,<high>` | a person, car or object, in hex. Answers show it as `high:low`, so swap the two |
| `v:1,2,3` | a place |
| `s:text` | text |

### What is different from FiveM

- **Angles are radians**, not degrees. 0 is north, and you face `(-sin h, cos h)`.
- **Model hashes are 64 bits.** Weapon and weather hashes are 32.
- **An entity is a 128-bit id** (`Guid`), not a small number.
- **Names and arguments differ.** A native with a name you know may take other
  arguments here. Check TESTED.md or try it first.
- **`CREATE_PED` and `CREATE_VEHICLE` don't answer with what they made.** It
  comes a frame or so later: find it with `GET_CLOSEST_PED` or
  `GET_CLOSEST_VEHICLE`. Their last slot must be `0x80000004`, or the game
  crashes later. The example shows how.
- **Some natives take one packed block** instead of separate arguments, as
  `CREATE_VEHICLE` does.
- **The `NETWORK_` natives mostly do nothing.** This build has no online mode.
- **The control natives don't see keys.** Use `key_pressed` and `pad`.
- **Natives only run in a tick, a command or `on_unload`.** From another thread you get `None`.

### Found out what one does?

Add it to [`ours.json`](../../crates/larp-mod-api/natives/ours.json) with its
arguments and what you saw, then run `python gen.py` in that folder. Put
`"tested": false` if you haven't called it in the game. It's the most useful
small pull request you can make: the next person doesn't have to find out again.
