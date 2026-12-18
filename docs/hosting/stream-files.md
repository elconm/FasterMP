# Resource downloads

A resource can send players texture files that replace the game's own: a
livery, a sign, a uniform print. The player's game downloads them when it joins
(after the player agrees), checks each file's header itself, and uses them in
place of the game's texture of the same name. **They stay in use until the
player restarts the game**, also after leaving your server and in story mode
(see "What stays until a restart").

In a native resource set `stream = true` in resource.toml. Place the files
under stream/ next to the manifest; FiveM resources opt in automatically.
Native `stream_required = true` requires only that resource's files before
admission. Optional files download separately while playing. Older clients and
bots still join without files. Do not use this flag as proof a player has
anything installed.

In server.toml, before any table:

    stream_player_kib = 512
    stream_server_kib = 4096

Rates are payload KiB/s, minimum 1. Set the total well below spare upload
capacity. At the server console use `downloads` for active key prefixes
and files. Changes apply on reconnect; restart the resource after changing
files. Keep the folder stable, private and free of links. No external mirrors.

## What a server may send

Texture dictionaries: files ending in `.ztd`, named like the game's own
(`blips.ztd` replaces the game's `blips`). The game's own models, cars, clothes,
sounds, archives, data files and scripts are not sent: any other file in
`stream/` stays on the server, so a resource made for another server still
starts.

One kind of FasterMP's own may go in `stream/` as well: sounds (`.opus`). The
game never reads them. FasterMP reads them with its own checks, all of each
file, on the server when the resource starts and in each player's game before
it is used (see [Stream data for script authors](../modding/stream-files.md)).
A resource with one that fails a check does not start, and the console says why.
They go only to a game that says it uses them; an older game gets the textures
alone and joins as before. Games play sounds when the resource's client scripts
ask (`sound.play`), unless the player turned servers' sounds off.

A model file (`.s6mo`) in `stream/` stays on the server like any other file. A
server's models go in the resource's `models` list instead
([own models from a server](../modding/own-models.md#from-a-server)).

A `.ztd` only
replaces a texture the game already has, it does not add a new name. The file
names are
[limited](../modding/stream-files.md), and the server checks each file's
header when the resource starts and refuses the resource with the reason if one
is wrong. A loose file the game reads must be built the way the game's own are:
see [Stream data for script authors](../modding/stream-files.md).

## What the player sees

The server browser (F8) opens on its own and asks before anything is
downloaded, whatever the size: how many files, how big, and whether they are
needed to join. **Download** agrees, **Join without them** joins without
(optional files only) and **Leave this server** disconnects. **Not now** closes
the browser and leaves the question open: F8 shows it again until it is
answered or expires. The browser opens once for each offer, in front of the
console if that is open, and again on every new connection that asks: after a
server restart or a reconnect the player sees the question again.

The console and a notification ask too, saying the server sends files for its
resources, not scripts: textures that replace the game's own and sounds its
scripts play, while the player is on it.
`streams download CODE`
accepts, `streams without CODE` joins without (optional files only), `streams
cancel` stops. A prompt expires after three minutes. Approval covers only the
selected required or optional group, the exact catalogue and this TLS
certificate, in memory only. `streams` shows bytes, speed and ETA or the offer.
Use `disconnect` to leave. A required cancellation ends the join.

Each file is checked whole against the hash in the catalogue and by its header
before it is given to the game. The game then uses it for a texture it has not
drawn yet. **A texture the game has already drawn stays as it was until the
game is restarted**, and the game says so in the console when it happens. The
`sixm-host.log` has one line for every file given to the game and the server it
came from. A file that passes every check can still crash the game, because
the game reads it with its own code.

## What stays until a restart

The game is never left asking for a file that has gone. A file given to the game
stays given, and is kept in the cache, until the game is restarted: leaving the
server, or joining another, does not take it away. A server that changes a file
reaches players with the new one at their next game start, and a player who
joins a second server that sends a file of the same name as the first server's
sees the first until a restart. The game says so in the console.

## Safety

- The player agrees per download before any file is used.
- Only `.ztd` reaches the game, checked by its header: the `RSC8` magic, a header
  version that has loaded in the game, section sizes that add up to the file's
  size, every section above 64 KB a whole number of 64 KB blocks, at most 128 MB.
- `.opus` (at most 32 MB, ten minutes) is read whole by FasterMP's own code,
  never by the game's.
- Every file is pinned by SHA-256 in the catalogue the server sends over its TLS
  session and checked whole before it is used.
- The cache is in FasterMP's own data folder, apart from the game's install folder
  and any source tree. Shared hash cache: 20 GB including working space;
  leave 256 MB free beyond the requested space. It never removes a file the game
  was given.
- A direct unpinned connection does not authenticate a host name; prefer a
  verified fingerprint.
- It uses the game's own loose-file streaming and changes none of its code, so no
  archive is rebuilt, no key is used and no signature check is changed. If VISE's
  own `vise-vfs.asi` is in the game, FasterMP leaves the files to it and says so in
  `sixm-host.log`.
