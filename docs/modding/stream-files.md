# Stream data for script authors

Do not add stream/ to client scripts or UI file lists. These files are not
part of the resource bundle. There is no script API for opening, mounting,
executing or approving downloads. Handle players with no content gracefully:
a player who refused the files, or whose game already drew the texture, sees
the game's own.

What is sent is [explained for hosts](../hosting/stream-files.md). Two kinds
are sent:

- `.ztd`, a texture dictionary. It replaces a game texture of the same name for
  the player until their game restarts. A name the game does not have is not
  added. The game reads it with its own code.
- `.opus`, a sound (below).

Any other file in `stream/` is left on the server. In particular, game model,
clothing and sound files (`.zdr`, `.zft`, `.zdd`, `.awc` and the like) are never
sent: the game's own parsers would read them, and they are not built for files
from strangers. A model file (`.s6mo`) stays on the server too: a server's
models go in the resource's `models` list
([own models from a server](own-models.md#from-a-server)). A sound goes only to
a game that says it uses them. Games play sounds when a resource's client
scripts ask (`sound.play`). A player who turned sounds off (`sounds off`)
doesn't download them.

Use short ASCII names (letters, digits, underscore, hyphen), one extension.
Example: stream/liveries/police.ztd. No links or archives. Up to 8
components, 80 bytes each, 180 bytes relative; 1,024 files across all
resources, 128 MB each (32 MB for a sound), 16 GB total.
Empty files are rejected. SHA-256 checks integrity only. Never treat cached
bytes as trusted.

## Sounds (`.opus`)

Ogg Opus, as `ffmpeg -i in.wav -c:a libopus out.opus` or `opusenc` writes it:
mono or stereo, at most ten minutes. FasterMP plays it with its own Opus
decoder, the one that decodes voice chat. Every page and packet is checked: one
stream, pages in order with correct checksums, the Opus headers on pages of
their own, whole Opus packets, and positions that add up.

A resource's client scripts play its own sounds, for the player whose game runs
them: nothing goes to other players, whose copy of the script plays its own.
A sound with a place in the world is heard from the camera, quieter with
distance and to the left or right; without one it plays as it is:

```lua
-- client script; stream/sounds/horn.opus in the same resource
local id, why = sound.play("sounds/horn.opus", { at = { x = 100, y = 200, z = 30 }, range = 50 })
if not id then print("no horn: " .. why) end
```

A sound with a place plays as mono. At most 8 play at once, and a resource
starts at most 10 in 5 seconds. The player can turn servers' sounds off or down
(`sounds off`, `sounds volume 50`). The file is read and checked again when it
first plays. See `sound.play`, `sound.stop`, `sound.move` and `sound.playing` in
the [reference](reference.md).

## Textures (`.ztd`)

A file must be built as the game's own are (a resource file with an `RSC8`
header). The server refuses the resource when one fails the check, with the
reason. The header is 16 bytes: `RSC8`, a version word (`0x1F03` is the one
known to load), the system section's size and the graphics section's size, with
flags in the low bits. The file's length is 16 plus both sizes, and a section
above 64 KB must be a whole number of 64 KB blocks (pad it with zeros): such a
file that was not padded crashed the game.

Why only these kinds, and what comes next: [Models, sounds and clothes from a
server, safely](../dev/safe-streams.md).
