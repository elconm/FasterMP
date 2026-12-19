# Models, sounds and clothes from a server, safely

A server's files reach every player who joins it. Anyone can run a server, so a
file from a server is a file from a stranger. This is how FasterMP lets servers
send models, sounds and clothes without giving a stranger a way into a
player's PC.

## The rule

**A file from a server is read only by code that was written to read files from
strangers.** The game's own parsers were not. A game model, fragment or sound
bank (`.zdr`, `.zft`, `.zdd`, `.awc`) is full of offsets and counts that the
game follows without checking. A crafted one can crash every player's game, and
crafted well enough, run code on their PC. A check of its header can't prevent
that, and a full check would need every structure of every kind mapped and kept
up to date with game updates.

So a server sends FasterMP's own plain formats. They are short, they hold
numbers only (no offsets, no pointers), and they are read by small checkers in
`crates/larp-net/src/streams/` with `#![forbid(unsafe_code)]`, all of each file,
before it is used:

| Kind | Read by | What becomes of it |
|---|---|---|
| `.ztd` texture | The game (header checked) | Replaces a game texture of the same name. The one exception, kept from before: textures are simple and needed for liveries. |
| `.opus` sound | `streams::sound`, then the Opus decoder voice chat uses | FasterMP plays it through its own audio output. |

Models are not sent through `stream/`. A server's models already have one route,
the resource's `models` list ([own models](../modding/own-models.md#from-a-server)),
with its own checks and caps (16 files and 16 MiB per resource, 64 parts per
file). One route and one format keep a model file meaning one thing. A `.s6mo`
left in `stream/` stays on the server, like any other file that isn't sent.

Every check runs twice: on the server when the resource starts (so the host sees
the reason) and in the player's game before use (a server can be modified).
Downloads stay as they were: the player agrees first, every file is pinned by
SHA-256 in a catalogue sent over the server's TLS session, and the cache lives
in FasterMP's data folder.

## Old and new games

Sounds go only to a game that offers `world::STREAM_SOUNDS`. Every other game is
offered the textures, as before, so an older game never sees a kind it doesn't
know (it would refuse the whole catalogue). Servers accept the bit now. A game
withholds it until it plays sounds.

## What each kind needs before games take it

1. **Clothes.** Clothes are models of a person's parts. They would go through
   the same `models` list, with people's stock parts as targets, plus `.ztd` for
   their textures. The loader must first learn the layout of a person's parts
   (they are bound to bones), the same work car parts need. Until then the
   loader refuses them, as it refuses car parts.
2. **Sounds.** Done: `stream_sounds` keeps the staged `.opus` files of each
   resource, reads and checks one again when it first plays, decodes it with
   the Opus decoder voice chat uses and mixes it on a thread of its own into
   the default output (as the server radio plays). Client scripts call
   `sound.play` (at a place, heard from the camera, or as it is), `sound.stop`,
   `sound.move` and `sound.playing`; only a resource's own files, for this
   player only. At most 8 play at once, 10 starts in 5 seconds a resource. The
   player's `sounds off` stops them and withholds `STREAM_SOUNDS` from the next
   join; `sounds volume` sets how loud.

Each one is its own pull request.

## Not covered

- New model names, larger models and own collision: own models change stock
  parts only.
- The game's own sound banks. Sounds play beside the game's audio, not inside it.
