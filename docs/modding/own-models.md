# Own models (experimental)

Put a shape of your own in place of one of the game's stock shapes. Every copy of that stock model
then shows your shape. A server can send it to every player ([From a server](#from-a-server)), or
you can try it in your own game with files on your PC.

Tested in the game: six kiosks along the shore showed a diamond instead, from the first load on.

## What it can and can't do

- **Can:** change the position and the normal of every corner, and which corners make each
  triangle. A shape may be smaller than the stock one, never larger: at most as many corners
  and triangles, and inside the stock part's box.
- **Keeps:** the stock colours and materials, and its collision. The stock shape's collision
  stays, so your shape can't be walked through differently.
- **Can't yet:** larger shapes, new models (a new name), and pictures.

## Steps

All commands go in the F9 console, in free roam.

1. **Find the stock part.** Run `models watch 60`, then go where the model loads for the first
   time. After a minute the game writes `watch-<time>.txt` in
   `%LOCALAPPDATA%\larp\mods-data\sixm\models`. Each line is one block the game loaded: time,
   length, corner count, layout, SHA-256, and for corner blocks `box low high`. A model's
   triangle block is the line after its corner block. The box is in the model's own space: a
   street kiosk is `-0.418,-0.418,0.000 0.418,0.418,2.234`.
   Once map files are in, `mod sixm parts` lists the models near you by key.
2. **List it.** Write `targets.json` in the same folder: one entry per detail level.
   ```json
   [{"part": 0, "lod": 0, "low": [-0.418, -0.418, 0.0], "high": [0.418, 0.418, 2.234],
     "points": [2400, "<corner block SHA-256>"], "triangles": [672, "<triangle block SHA-256>"]}]
   ```
3. **Make the shape.** Files are `*.s6mo` in the same folder. There is no maker tool yet. For
   now `OWN_MODELS_DIR=<folder> cargo test -p sixm --lib own_models::maker -- --ignored`
   writes `diamond.s6mo`, a diamond that fills each listed box.
4. **Switch on.** Run `models on`. Every load of the listed stock blocks from then on shows your
   shape, the first one included: no second watch needed. `models` shows the counts: both halves
   `offered` once per load, `replaced` up, `refused` 0. Turn it off with `models off`. That only
   stops later loads: what's already loaded stays until it unloads.

A model that is still loaded when you switch on keeps its stock shape. Your shape shows the next
time the game loads it.

## From a server

Put a model file in your resource and list it in `resource.toml`:

```toml
models = ["models/kiosk.model.json"]
```

A model file is the list entry from step 2 plus your shape, as JSON:

```json
{"version": 1, "parts": [{"part": 0, "lod": 0,
  "low": [-0.418, -0.418, 0.0], "high": [0.418, 0.418, 2.234],
  "points": [2400, "<corner block SHA-256>"], "triangles": [672, "<triangle block SHA-256>"],
  "corners": [[x, y, z, nx, ny, nz], ...],
  "faces": [[0, 1, 2], ...]}]}
```

- `corners` holds each corner's position and unit normal, inside `low`/`high`. `faces` lists
  three corner numbers per triangle.
- Limits: up to 8 files and 2 MiB per resource, and 64 parts per file. Each part can have as many
  corners and triangles as the stock part, no more.
- The server checks every file before the resource starts, and every player's game checks it
  again.
- Players get it when they join, from the first load on. It stops when the resource stops or the
  player leaves. A player can turn it off with `models server off` (back on with
  `models server on`). While the server's models are on, the player's own `models on` waits.
- If two resources change the same stock part, the first one to start keeps it.

Tested in the game: a resource on a local server turned six kiosks into diamonds for a player
with no files of their own.

## Adding a prop of your own

There are no new model names yet, but a stock model can carry your shape: a **donor**. With
[map files](maps.md) and a model file in the same resource:

1. **Pick a donor** that is rarely seen in the world, with at least as many corners and triangles
   as your shape and a box it fits in. `models watch` shows each part's corner count and box.
   Every copy of the donor in the game gets your shape, so a rare one is best.
2. **Give it your shape:** a `models/*.model.json` file for the donor's part (above).
3. **Place it:** `objects` entries with the donor's key in a map file. Each one shows your shape.
4. **Hide the donor's own copies** where they would stand out: `hide` entries with the donor's key.
   Hides never touch your map's own objects, so your placed ones stay.

The donor's collision and colours stay. Its stock collision is solid where the stock shape was, so
pick a donor of about the same size, or set `solid` to false for something people can walk through.

All of this was tested together in the game: placed kiosks with the server's shape on them, next to
hides of stock parts.
