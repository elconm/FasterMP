# Apps in the game's own phone

Client Luau. A resource can put apps of its own into the game's phone (arrow up
or d-pad up), with no web page: a tile on the home screen with its own name
and icon that opens one of the stock app screens, filled with the resource's
words, rows and pictures. What the player picks comes back as events.

Everything here is local to one player's game. The phone is a menu: what a
choice *does* (money, jobs, cars) is still decided on the server, after a
`net.emit`.

See [`examples/phone_demo`](../../examples/phone_demo) for a complete app with
menus, sub-pages, a choice list, a server round trip and a Gallery of its own.

## What you can build

An app borrows the layout of a stock screen and fills it. It cannot place the
game's parts freely: a screen keeps its own arrangement and style.

| Screen | What an app gets | API |
|---|---|---|
| Settings (`a4feb6f7`) | a header (two lines), two rows, a section title and up to two more rows | `phone.screen_texts`, `phone.screen_rows` |
| Settings list page (row 1 opens it, like "Ringtone") | up to 11 rows with the round choice marks | `phone.screen_list` |
| Gallery (`1a7e17bc`) | up to 3 albums (title, cover, up to 19 photos each), the photo grid and the full-screen viewer | `phone.screen_gallery` |
| any borrowed screen | its words (labels) and its pictures as yours while your app is open | `phone.screen_texts`, `phone.screen_picture` |
| the home screen | your tile (name, icon), stock tiles hidden | `phone.app_add`, `phone.app_icon`, `phone.hide` |

Sub-menus are the list page filled again with other rows when a row is
chosen: the page changes while it is up.

## A small app

```lua
local SETTINGS = "a4feb6f7"
local appId = nil

local function start()
    if type(phone) ~= "table" or not phone.available() then
        return -- this build has no hook into the phone: offer another way
    end
    appId = phone.app_add("taxi", "Taxi", nil, SETTINGS)
    phone.capture(appId) -- choices reach this script, not the game
    phone.screen_texts("taxi", {
        ["0C7108C0"] = "Downtown Cab", -- the header's big line
        ["8C61189D"] = "Off duty",     -- its second line
        ["BF03BCA5"] = "Start shift",  -- row 0
        ["26806143"] = "Open rides",   -- row 1: opens the list page
    })
    phone.screen_list("taxi", { "Airport, 1.2 km", "Docks, 3.4 km" })
end

local function poll()
    for _, e in ipairs(phone.events()) do
        if e.kind == "select" and e.app == appId then
            if e.list then
                net.emit("taxi:accept", e.index)      -- the server checks it
            elseif e.index == 0 then
                net.emit("taxi:shift")
            end
        end
    end
end
```

Call `poll` from a timer or tick; events are kept until read (up to 64).

## Functions

All are client functions in the `phone` and `text` tables. Ids are 8 hex
digits (an app's tile id), picture keys 16 hex digits, labels 8 hex digits or
a label's name. Bad arguments raise. Everything a resource set goes when it
stops.

| Function | Arguments | Result and limits |
|---|---|---|
| `phone.state` | none | The phone in the player's hand: its state number and name (see [below](#the-phone-in-hand)). |
| `phone.available` | none | Boolean: this build's phone can be changed. Check it first. |
| `phone.app_add` | `name, words, icon?, screen?` | The new tile's id. `name` is your key for it; `words` its name on the home screen; `icon` a stock app whose icon it shows; `screen` the stock app whose screen it opens (without one, a launch opens nothing and comes as a `taken` event). Up to 12 apps. Shows from the next time the phone opens. |
| `phone.app_remove` | `name` | Boolean: there was such an app. |
| `phone.picture` | `name, base64png` | A picture's key. A PNG (up to 512 × 512, 1 MB) sent as base64 text in the bundle; loaded into this game's picture store. Up to 16, kept until the game ends. |
| `phone.app_icon` | `name, key` | The tile shows that picture as its icon. |
| `phone.screen_texts` | `name, {label = words}` | The words the borrowed screen shows while the app is open (up to 64, 256 bytes each). Shows the next time the app opens. |
| `phone.screen_rows` | `name, 0..2` | Settings: how many of the section's extra rows show. |
| `phone.screen_list` | `name, {words, ...}` | Settings: the rows of the list page row 1 opens (up to 11, 256 bytes each); an empty table for none (row 1 is then a row like the others). Changes show at once while the page is up. |
| `phone.screen_gallery` | `name, {{title, cover?, photos = {key, ...}}, ...}` | Gallery: these albums and photos and nothing else. Up to 3 albums; an album shows up to 19 photos (the slots of the game's largest album). No `cover`: its first photo. |
| `phone.screen_picture` | `name, from, to?` | A picture of the borrowed screen (its key in the game) shown as yours (`to`, from `phone.picture`) while the app is open; nil undoes it. Up to 16. |
| `phone.capture` | `id, on?` | Choices in that app (one of yours, or a stock app) stop reaching the game and come as `select` events only. Back and exit still work. |
| `phone.hide` | `id, on?` | Hides a stock app's tile (from the next time the phone opens), or shows it again. Up to 16. |
| `phone.take` | `id, on?` | A stock app's launch opens nothing in the game and comes as a `taken` event. |
| `phone.events` | none | The events since the last call: `{kind, app, index, id, list}`. |
| `text.set` | `label, words` | The game shows these words for that label (anywhere), until cleared. One resource per label. |
| `text.clear` | `label` | Boolean: it was yours and is the game's again. |
| `text.get` | `label` | The words shown now, or nil. |
| `text.label` | `words` | A new label of your own with these words (its hash). |
| `text.hash` | `name` | A label's hash for its name, or nil. |

### Events

| `kind` | When | `app`, `index`, `id` |
|---|---|---|
| `focus` / `lost` | a home tile gets or loses the focus | the tile's app |
| `launch` | a stock screen opened (also yours with `screen`) | the app |
| `taken` | a taken app or a tile of yours without a screen was launched | the app |
| `row` | a row inside an open app got the focus | the open app, the row's index |
| `select` | a row was chosen | the open app, the row's index; `list` true on the list page |
| `back` / `exit` | back inside an app, or the phone put away | the open app |

On a borrowed Settings screen the rows are: 0 and 1 the two rows (1 opens
the list page when the app has one), 2 the section title (it cannot be
chosen), 3 and 4 the extra rows.

## The phone in hand

The phone's screens are one half; the other is the phone as a thing in the
player's hand. `phone.state()` gives its state, and the `phone_state` event
comes each time it changes (once per change, before that frame's `tick`).
Both work without the screen hook (`phone.available()` false) and only read:
nothing here opens, closes or changes the phone.

```lua
on("phone_state", function(state, name)
    if name == "camera" then
        -- the player is taking a photo
    elseif name == "away" then
        -- the phone is put away
    end
end)
```

| State | Name | When |
|---|---|---|
| -1 | `away` | no phone in hand |
| 9 | `home` | out, on the home screen or an app's screen |
| 13 | `camera` | the Camera app |
| 5 | `closing` | being put away after back |
| 14 | `closing` | being put away from the camera |
| 0 | `calling` | a contact was picked to call |
| 4 | `call` | about 2 s later, until the call ends |

These are from two runs on foot on build 194. The game has other states:
their numbers come with a nil name. A call someone answers, the phone in a
car and other apps have not been tried yet.

Other players see it too. While the phone is out, each state the table
names goes in the player's states (the `PHONE_HELD` capability, the `PH01`
extension: one byte, nothing while the phone is away), and the copies of
that player in the others' games take a phone out in the same state, change
it with theirs and put it away. Only on foot: a copy in a vehicle has no
phone. Games and servers from before it send and show nothing, and still
play with those that do. Scripts cannot set it: it is the game's own
phone, as the player uses it.

## Labels of the screens

Find a screen's labels with the F9 console: `mod sixm gametext asked on`,
open the screen, then `mod sixm gametext asked list` (each label with its
words). Pictures likewise: `mod sixm gamephone asked on|list`.

| Screen | Label | Shows |
|---|---|---|
| Settings | `0C7108C0` | the header's big line |
| Settings | `8C61189D` | the header's second line |
| Settings | `BF03BCA5`, `26806143` | rows 0 and 1 |
| Settings | `4E692A09`, `22D8A919` | the section title and its first row |
| Gallery | `82ee0db3` | the head of an album ("Gallery") |
| Gallery | `9530ab91`, `54f18f9a` | the full-screen viewer's two lines (the same for every photo) |

Stock app ids in free roam, in the order of the home grid (14 tiles on build
194):

| Tile | Id | App |
|---|---|---|
| 1 | `de4c1007` | WhatUp |
| 2 | `bb08193c` | Scooter Bros |
| 3 | `c703db5f` | RydeMe |
| 4 | `daaf4950` | Contacts |
| 5 | `25584db6` | Camera |
| 6 | `0c727881` | BuckMe |
| 7 | `00945ad8` | Fitness |
| 8 | `1a7e17bc` | Gallery |
| 9 | `590c3b27` | Snapmatic |
| 10 | `6eaf6b7d` | News |
| 11 | `5e18de2b` | Weather |
| 12 | `67158214` | Vice City Real Estate (a list of eight rows) |
| 13 | `c55f9698` | WAiNK (opening it puts the phone in state `0`, `calling`) |
| 14 | `a4feb6f7` | Settings |

## Limits

- The layouts are the game's. A list draws every entry with its own template:
  an entry of another app's kind put into it is drawn as one of its rows.
- One borrowed screen per app; an app cannot open another stock screen from
  inside its own.
- The main Settings screen reads its words when it opens: changes there show
  the next time the app is opened.
- The game's font has no `●` or `○`; `‹ › »` work.
- Hooks, offsets and ids are those of one build of the game. Where the code
  of the game does not match, `phone.available()` is false and nothing is
  changed.
- Contacts crashes the game in free roam on its own; hide it.

## How it works

The phone's screens are the game's script UI: scripts fill data objects
(fields and lists) and the UI draws them with fixed layouts. FasterMP reads the
phone's event channel (and clears a record's type where a choice is
captured), changes the home grid while the script fills it, keeps a
borrowed screen's fields while one of your apps is open and gives the
script's values back after, and answers the UI's text and picture lookups
for your labels and pictures. Writes to the scripts' data happen on the
scripts' own thread only.

The channel, the home grid, text and picture findings for this build are
from VISE (letilav0/VISE, MIT); the borrowed screens, list page, Gallery and
events are FasterMP's own.

## Research commands

F9 console, for finding labels, pictures and data of screens. They read the
game's memory and some write it: for development only.

Reading: `mod sixm gamephone status | held [log on|off] | log on|off | events | home | grid | objects | inventory on|off|save | asked on|off|list | appended on|off | deep <object> | dump <object> | dumpat <addr> | listat <addr> | fieldlog on|off`; `mod sixm gametext status | get <label> | asked on|off|list`.

The phone in the player's hand: `gamephone held` reads it once (state, active,
mode, model, whether the ped can use the phone and its camera, the camera's
lens and filter) from the MOBILE natives, and `gamephone held log on` writes a
`phone held:` line to the log each time one of them changes. Nothing is
written to the game. What the state numbers mean is still unchecked: see
[the MOBILE natives](../../crates/larp-mod-api/natives/reference/MOBILE.md).

Trying things without a resource: `gamephone add | borrow | texts | rows | picture | icon | remove | hide | show | take | give | capture | release | swap`; `gametext set | clear`.

Writing the game's memory directly: `gamephone poke 8|32 <addr> <value>`, and `gamephone mix on|off` (puts a Gallery album card into the Settings list page: the experiment behind the first limit above).
