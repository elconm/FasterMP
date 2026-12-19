# Map files: objects placed for every player

Declare `maps = ["maps/yard.map.json"]` in resource.toml. This is **public data**
sent with the resource even without a client script. Use only paths below
`maps/` ending in `.map.json`, with ordinary UI asset filenames. Do not list
them again as scripts, files or UI pages. Without client scripts or a UI page,
a resource declaring maps cannot also declare `files`.

Example format (illustrative hashes, not verified game models):

```json
{"version":1,
 "objects":[{"model":"0x1111111111111111","pos":[10,20,30],"rotation":[0,0,90],
             "solid":true,"frozen":true,"distance":150}],
 "hide":[{"model":"0x2222222222222222","pos":[10,20,30],"radius":1}]}
```

`model` is a model key, or the name of a [named model](own-models.md#by-a-name-of-its-own) in
the same resource (the server puts its donor's key in its place).

The resource's server scripts can read the validated text with
`maps.read("maps/yard.map.json")`; client scripts use `files.read("maps/yard.map.json")`.
No map data is executed or automatically mounted as a UI asset.

## In the game

Every player's game places the `objects` itself, with no script needed:

- An object is made when the player comes within its `distance` (metres, from
  the player to `pos`) and removed when they are 25 m beyond it. Keep
  `distance` to what can be seen: the nearest 400 objects of all map files are
  in a game at once, and up to 4 are made per fifth of a second. A map may hold
  a whole city's objects: the game only goes through those near the player.
- `pos` is where the object's own origin goes, exactly (no offset to the
  ground). `rotation` is in degrees about X, Y and Z. `frozen` keeps it from
  moving; `solid` false lets people and cars pass through it.
- One the game removes by itself (or that something breaks) is made again.
- An object is only made where nothing of its model stands within 2 m, so a
  map never takes another feature's prop for its own. Two objects of the same
  model closer than 2 m wait for each other, and one may not appear: keep them
  apart.
- A person's or a car's model is skipped, like a model the game does not have.
- A model the game does not have is skipped and named in the game's log;
  `mod sixm maps` in the console shows, per resource, how many entries there
  are, how many are in the game, and how many were skipped.
- Restarting the resource replaces its objects; stopping it or leaving the
  server removes them.

## Hiding the game's own parts

A `hide` entry takes the game's own parts of `model` out of a sphere (`pos`,
`radius` in metres) in every player's game. Anything whose shape reaches into
the sphere goes, so keep `radius` small where the same model stands nearby.

- It hides what the map itself put there (posts, signs, benches, a whole
  pier), never objects that scripts made. Your map's own `objects` are never
  hidden, so a map can take a stock part out and put its own in its place.
- The game drops a hide when the place streams out, so every player's game
  keeps it up while they are within 500 m of the sphere. It is made again
  every 2 s, so a part that streams in may show for up to 2 s.
- Stopping the resource or leaving the server brings the parts back.
- At most 1024 hides in a game at once (of the 32768 entries a resource may have).

### Finding a part's model key

Stand next to the part and type `mod sixm parts` in the game's console
(`parts 2` for a 2 m sphere, up to 50). It lists the game's own parts there
by model key, nearest first, with how many and where the nearest one stands.
It ends with a `hide` entry for the nearest map part, ready to paste. To check
which part a key is, `mod sixm parts hide 0x<key>` takes that model out near
you, and `mod sixm parts show` brings it back.

Only the game's own models can be placed. A model that is not in the game
(new shapes, buildings of your own) is the next step.

Up to 16 maps, 4 MiB total, 32768 entries total per resource (a game takes
131072 objects of all resources; games before this limit take 2048 per resource
and 512 KiB, and use no map of a resource over that). Each map needs
at least one entry; unused arrays can be omitted. Hashes are nonzero strings
with 16 hex digits after 0x, never Lua numbers. Position: XYZ in metres
(±100000 each), rotation: XYZ in degrees (±360 each), distance: 1–1000 m,
hide radius: 0.1–25 m. These are format bounds, not engine limits.
