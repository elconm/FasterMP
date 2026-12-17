# FasterMP resources

Each folder here is a resource. Start with [writing a resource](https://github.com/traidy2222/FasterMP/blob/main/docs/modding/README.md), then use the **[script and manifest reference](https://github.com/traidy2222/FasterMP/blob/main/docs/modding/reference.md)** or [eight complete examples](https://github.com/traidy2222/FasterMP/blob/main/docs/modding/recipes.md).

The [chat resource](chat) has scripts on both sides. The server decides who receives messages; the client draws the chat box. For browser pages see [NUI](https://github.com/traidy2222/FasterMP/blob/main/NUI.md). For a folder containing a Lua manifest see [porting](https://github.com/traidy2222/FasterMP/blob/main/docs/modding/fivem.md); check the author's licence before sharing a port.

The server's resources directory defaults to `resources`. Use `resources` in its console to list them, `refresh` to discover folders, and `start <name>`, `stop <name>` or `restart <name>` to manage one. Restart distributes changed client scripts to connected players. See [hosting](../HOSTING.md) for setup.

The [save resource](save/server.luau) restores free-roam position and either a ped with its preset or the player's own clothes. It moves older records from `store.json` to the database on return; with the database off it uses the file. Story saves stay separate.

Race and sprint results are local server events (`race:finished` and `sprint:finished`). An optional game mode can decide what they earn. Previously bundled folders no longer in the distribution remain host-owned and keep their existing autostart settings. Check for overlapping commands before adding a new mode.

The [race resource](race/server.luau) runs car races: `/race new` to host, `/race join` to take part. The server owns the race and checks every checkpoint; see the [design](https://github.com/traidy2222/FasterMP/blob/main/docs/dev/races.md). Tracks saved with `/race save` go in its `store.json`; the ones that come with the server (the `gellhorn` race at Gellhorn Raceway) are in [races.luau](race/races.luau).

The [bug resource](bug/server.luau) accepts `/bug <what happened>` once every 20 seconds per player, taking the first 300 bytes of text. It saves numbered reports in its own `store.json` with location when available, nearby context, a status initially set to `new` and identifying details. Keep the file private. Use `bugs` in the server console for the latest ten.
