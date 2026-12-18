# FasterMP

Multiplayer for the title under larp, in three parts:

- `mods/sixm`: the game's side, a larp mod (`mod sixm ...`).
- `crates/larp-net`: the network over QUIC (quinn). Reliable messages (hello, pings, joins and
  leaves, resources, script events) go as JSON on one stream; player states go as unreliable datagrams.
- `apps/sixm-server`: the server, which holds who is in and relays, plus `bot`, a headless client.
- `crates/sixm-script`: the sandbox resources run in (Luau), on the server and in the game.

**Resources.** As in FiveM, a server's game (its chat and the rest) is made of resources: folders
of Luau scripts in the server's `resources/`. The server runs their server scripts and sends their
client scripts to every player, who runs them in a sandbox (no files, no network, time and memory
limits); a game keeps them by hash. The chat is the default resource (`apps/sixm-server/resources/chat`):
**T** opens the chat box, `/me`, `/l` (near), `/w` (whisper), `/r`, `/help`. How to write one:
`apps/sixm-server/resources/README.md`.

**The console (F9)** is FasterMP's own, as FiveM's F8 is: FasterMP's commands in the game (`servers`,
`join 1`, `name ...`, `players`, `resources`, `help`), and FasterMP's and the resources' messages. Server
scripts can't use it.

No Rockstar or Xbox Live services are involved. A player is a local key (`identity.key` in the mod's
data folder) plus a name. The server checks the key by challenge and signature. The same key proven
again (a game that crashed and came back before its old connection timed out) takes over: the old
connection is closed and leaves as usual.

## First join on servers with onboarding enabled

1. If you do not have a character name, FasterMP opens a welcome screen when the game is ready. With a name saved, you can open the server browser with **F8** or **RB + D-pad Up**.
2. Read the welcome card. Type a character name with the keyboard, then press **Enter** or pad **A**. **Esc** or pad **B** goes back. Names are 3–16 ASCII characters: letters, digits, single internal spaces, underscores or hyphens. Start and end with a letter or digit. \`player\` and \`unnamed\` are reserved.
3. Choose Free Roam or Story Mode. If a mode change is needed, press **M** (pad **Y**): the game loads your last save in the other mode and joins by itself, without a restart. Progress since that save is lost. The server checks availability when you join. Capitalisation does not make a second name available. If the name is taken, choose another. Use the same installation to keep the same identity.

### Quick commands

| Where | Command | What it does |
|---|---|---|
| F8 | Server browser | Pick a server and mode. |
| F9 | \`help\`, \`rules\`, \`players\` | See client commands, the starter rules, or who's in the session. |
| F9 | \`name <name>\` | Set the name for your next connection. |
| F9 | \`disconnect\` | Leave your session. |
| Chat (T) | \`/help\`, \`/me <action>\` | See the server's chat commands or describe an action. |
| Chat (T) | \`/w <player> <message>\` | Whisper to another player on servers with the default chat resource. |
| F3 | Spawn menu | Spawn a car or change character. \`/ped reset\` restores yours. |
| Unbound | Hot mic on / off | Optional in Voice chat settings or `voice hotmic on` / `voice hotmic off`. Stay in front and watch the HOT MIC mark; menus do not mute it. |
| Unbound | Radio (hold) | Talk on a radio channel, on servers that have them. Set the key in Settings, under Controls, or with `mod sixm bind radio <key>` (`mouse5`, `capslock`). It does nothing until a server puts you on a radio channel. |
| Unbound | Radio 2 (hold) | A second radio key, for a server that puts you on two radio nets at once: this one talks on the `"radio2"` net and Radio on the `"radio"` net. Set it in Settings, under Controls, or with `mod sixm bind radio2 <key>`. It cannot share a key with Talk or Radio, and does nothing until a server puts you on a `"radio2"` channel. |
| N (hold) | Proximity voice | Talk to players nearby. Change the key in Settings, under Controls, or with \`mod sixm bind talk <key>\` (\`mouse4\`, \`capslock\`, \`v\`). \`/voicerange whisper\|normal\|shout\` sets how far. |
| H | Passenger seat | Get into a car as a passenger. |
| Backtick | Player list | See who's online. |
| Chat (T) | \`/car\`, \`/dv\`, \`/blips\`, \`/bug <what happened>\` | Spawn or remove a car, toggle player markers, report a bug. |

Starter rules: respect other players; no harassment, cheats, or deliberate disruption. Follow any additional rules from the server host. Chat commands depend on the server's resources.

## Run it

```powershell
target\release\sixm-server.exe --resources apps\sixm-server\resources   # 0.0.0.0:30120, with the chat
target\release\sixm-server.exe bot 127.0.0.1 --name bob --walk --chat "hi" --chat-every 20 # talks, answers whispers
target\release\sixm-server.exe bot 127.0.0.1 --name bob --event shop:buy --args '["bread", 2]' --event-every 5 # sends a script event (--args: a JSON array, default []; --event-every 0: once)
target\release\sixm-server.exe bot 127.0.0.1 --name bot1 --walk # a client walking a circle
target\release\sixm-server.exe bot 127.0.0.1 --name w --path walk1.csv --model 0579851101e049d1
```

In the game, with `sixm.dll` in `%LOCALAPPDATA%\larp\mods`:

| command | what it does |
|---|---|
| `mod sixm name <name>` | the name to join as (kept in the mod's data folder) |
| `mod sixm servers` / `join <n>` / `join <host:port> <fingerprint>` / `site [url]` | the server list (the website, `apps/sixm-list`): list it, join the nth (its certificate checked against the listed fingerprint), or one given; `site` sets which list |
| `mod sixm connect <ip[:port]>` / `disconnect` | join a server or leave it; a dropped connection is tried again (2 s, then doubling up to 30 s) until `disconnect` |
| `mod sixm players` | everyone, with ping (every player is pinged every 3 s) and latest state |
| `mod sixm ping <id>\|all` | ping a player at once |
| `mod sixm resources` / `console [open\|close]` / `execute <line>` | the server's resources running here; FasterMP's console (F9); a command line as typed in chat (`execute me waves`) |
| `mod sixm puppets [on\|off]` | other players' puppets, with tracking error since the last report |
| `mod sixm record <name>` / `record stop` | write the player's states to `<name>.csv` for `bot --path` |
| `mod sixm spawn [model] [ahead]` / `walker` / `car [model] [ahead]` | spawn a ped, a walking ped or a vehicle (the Tulip, 3d45e1e69ec09232, by default; put on its wheels) |
| `mod sixm walk <id> ...` / `stop` / `obey` / `health` / `del <id>\|all` / `list` | steer (along the navigation mesh, around obstacles), change or remove what was spawned |
| `mod sixm find [r]` / `cars [r]` / `model` | adopt a nearby ped; vehicle models near the player; the player's model |
| `mod sixm share [model] [ahead]` / `objects` / `drop <id>` | a shared car every player sees; the shared objects and who owns each; remove one of ours |
| `mod sixm npcs` | the shared population: whose game runs the people here, NPCs we share, clones of others' |
| `mod sixm fights` / `spawnpoint [clear]` | hits given and taken, deaths, kills and the server's world; respawn here instead of where we die |

**Hosting.** `apps/sixm-server/HOSTING.md` is the guide for hosts; `apps/sixm-server/package.ps1` makes their zip (`dist/sixm-server-p<protocol>.zip`). `sixm-server init` writes `server.toml`, `admins.txt` and the default resources. **Hosting on the list.** `sixm-server --list https://<site> --name "..." --description "..." --tags a,b` lists the server (forward UDP to its port, or give a tunnel's address with `--public host:port`). `sixm-server links install` makes the website's Join buttons open in the game. See `apps/sixm-list/README.md`.

**Ids stay.** The server gives each key the same id for as long as it runs: a game that reconnects
(crashed, lost its network, or reloaded FasterMP) is the same player number, and a connection with the
same key takes over without the others seeing a leave. A reload of FasterMP says `Away` (the server
holds the id 15 s) and joins again at load. Dying never disconnects: the player respawns in place.

## Phase 2: how other players show

- **State.** Each client sends its state 20 times a second (larp-net `PlayerState`, protocol 11):
  - position, heading in degrees, speed, and velocity in a vehicle;
  - health, and the weapon (a 32-bit hash);
  - flag bits: walking, running, sprinting, in a vehicle, driver, jumping, crouching, ragdolled;
  - its velocity on foot too;
  - in a vehicle, its pitch and roll and the player's seat (-1 the driver, 0 and up passengers);
  - the vehicle's model and the ped's model, both 64-bit;
  - the sender's clock in ms.
- **Puppets** (`puppets.rs`).
  - Every other player becomes an obedient ped. It plays 100 ms behind the newest state, on the sender's
    clock, interpolated between the two states around that moment.
  - A player whose states come late or seldom plays later, by their own measured delay (`peer_delay.rs`,
    100 to 250 ms): their send interval plus room for their late states. On foot the body's pose
    playback keeps its own room. `SIXM_PEER_DELAY=0` turns it off.
  - In a vehicle a copy is driven at its owner's real-time speed in this game's units: a game below real
    time moves less far per second than its velocity says (`pace_of`, `local_pace`). `SIXM_REAL_TIME=0` turns it off.
  - On foot it is steered with TASK_GO_STRAIGHT_TO_COORD, aimed ahead of where it should be and at the
    sender's pace (walk 1, run 2, sprint 3). More than 6 m off, it is put in place.
- **Vehicles are synced by their driver.**
  - A driving player's puppet gets a vehicle of the same model, put in the driver's seat.
  - The vehicle is pushed by velocity: the driver's, plus twice the gap. Its heading is eased toward
    the sender's. More than 12 m off, it is put in place.
  - It stops for anyone on foot in its lane (the player, a spawn, anyone) out to about 0.8 s of travel,
    is never put in place onto someone, and is not spawned onto someone. (Before this a replayed path
    drove the puppet car through the player and killed them.) `mod sixm puppets` counts the ticks it
    stood still.
- **Passengers.** A passenger's puppet looks for a puppet vehicle of the same model within 8 m and is
  put in its seat ("riding"). With none near, it drives a copy of its own. Checked live: seat 0 of the
  driver bot's puppet car held the rider bot's puppet.
- **Jumps.** A jump starts when JUMPING turns on: TASK_JUMP, then the puppet is left alone for 1.1 s,
  since a new go-to task cuts the jump short. `mod sixm puppets` counts jumps (5 in 20 s for
  `--jump-every 4`).
- **Tilt.** A puppet vehicle more than 15 degrees off the sender's pitch or roll gets the whole rotation
  (a roll-over, a jump); below that the game's physics are left to it.
- **Fake client.** `bot --path` plays a recorded csv in a loop, with velocities from the path. `--seat N`
  rides as a passenger, `--jump-every S` jumps every S seconds, `--crouch-every S` crouches for S of
  every 2S seconds. Record csvs carry pitch, roll and seat in fields 8 to 10 (older 8-field ones still play).

### Not there yet

- **Crouching.** Puppets kneel with `TASK_DUCK` when their player is flagged CROUCHING and is not
  moving. Nothing reads the local player's own crouch (in free roam `pad ls` did not crouch them), so
  `world::is_crouching` stays false and only bots send the flag.
- **Aiming and shooting** (protocol 10). The state carries an aim point and the AIMING, SHOOTING and
  RELOADING flags (`IS_PLAYER_FREE_AIMING`, `IS_PED_SHOOTING` latched per tick, the camera ray).
  Puppets fire real bullets with no damage (`SHOOT_SINGLE_BULLET_BETWEEN_COORDS`, which works once the
  weapon is loaded).
- **Vehicle doors** (protocol 11) are synced from the driver. Checked live with a passenger door; the
  driver's door stayed shut on a puppet car with its driver seated. The engine is synced too. Lights, horn and siren are
  not synced: no getter for them is known yet.
- **Weapons on puppets** are given with `_GIVE_WEAPON_TO_PED_BY_DESCRIPTOR` and put in hand. Checked
  live: 119 of the 168 weapons can be given.
- **Armour.** This build has one health bar and no armour natives: nothing to sync.
- **Tilt** was only checked with level recordings; a recorded roll-over hasn't been replayed yet.

Tracking measured on one machine (localhost), with bots replaying recorded paths. A path's loop wraps
by teleporting back to its start, so each wrap shows as one "put in place" and a large max error; a
soak of about 3 minutes had no other snaps and no native faults:

| puppet | mean error | max error | put in place |
|---|---|---|---|
| on foot | 0.3 to 1.7 m | about 2 m | only at the loop's wrap |
| driving, at up to 13 m/s | 0.4 to 0.8 m | about 5 m | only at the loop's wrap |

## Phase 3: fights and a shared world

- **People** (protocol 9, `REPLICATION.md` phase C). Players near each other share one population: the earliest of them runs it and shares its NPCs, the others turn theirs off and show clones. Hitting a clone reaches the real NPC in its owner's game, which reacts as the game makes it; everyone sees the result.
- **Hits** (protocol 8, `REPLICATION.md`). Each game owns its own player's ped; the game's own hit
  detection decides every hit, and FasterMP carries that decision to the victim's game.
  - A puppet has its player's real health, so the game fights it as anyone: staggers, knock-downs.
    Within 8 m of our player it reacts to events (`SET_BLOCKING_OF_NON_TEMPORARY_EVENTS` off: on, it
    ignored being hit too); farther it ignores them, so the game's AI can't take it over.
  - Health the player takes off it (`HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY` with the player or the player's
    vehicle) goes to its player as an `Impact`: melee, bullet or vehicle, our weapon's hash and the bone
    hit (`GET_PED_LAST_DAMAGE_BONE`). The server passes it only to that player, only from someone near
    enough, and server resources may cancel it (`on("impact", ...)`).
  - An impact on us goes through `APPLY_DAMAGE_TO_PED(ped, damage, bone, source, false, weapon)` with our
    puppet of the hitter as the source: the game's own damage event, which is what a ped reacts to.
  - The puppet isn't steered for 1.2 s after a hit, nor while its player's state says ragdolled.
  - In Free Roam, players in the same shared vehicle can inherit each other's
    wanted stars. The title handles police response and escape locally. Only where the server's
    welcome has `SHARED_WANTED` (`wanted`, on by default) and outside races; otherwise the max wanted
    level is 0 while connected, as before (hitting a player would be a crime to the game).
  - States reach only players within 400 m of the entity.
- **Fists: puppets fight back when their player does.** This build has one player and no netcode of its
  own (player by index is `index == 0 ? the player : none`), so other players are puppet peds, and a
  puppet only does what its player does.
  - Puppets are put in the game's `CRIMINAL` relationship group. In the group a made ped starts in
    (0xA448EF1C) the player likes it, so lock-on passes it by and punches don't land.
  - When our player starts a melee action (`IS_PED_PERFORMING_MELEE_ACTION(ped, -1, 0)`), `Melee` goes to
    everyone with the player whose puppet it is aimed at (`GET_MELEE_TARGET_FOR_PED`). Every other game has
    our puppet attack the same ped with `TASK_MELEE` (one pointer to settings: +0 attacker, +10h target),
    and leaves it to swing for 1.2 s before steering it again.
  - The game's AI does no melee damage while connected (`SET_AI_MELEE_WEAPON_DAMAGE_MODIFIER(0)`), so a
    replayed swing never hurts anyone by itself: the damage comes as the `Hit` from the swinger's game.
  - The player must stay damageable by the puppets' group: named in
    `SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP(player, false, group)`, a group's peds took shoves without
    stumbling and punches never followed. In free roam the player is proof against blows instead
    (`SET_ENTITY_PROOFS`, bit 16), which leaves relayed hits alone; in the story the group is named only while
    a swing is replayed.
  - In `CRIMINAL` the game's AI starts fights of its own with the player (it took 40 health off in a test).
    Such a fight is ended with `CLEAR_PED_TASKS`, at most every 0.5 s and not during a replayed swing.
    Clearing it with `CLEAR_PED_TASKS_IMMEDIATELY` every tick crashed the game mid-melee (title+0x8119FD,
    a null pool read in the player's melee update).
- **Deaths.** When our ped dies, `Died` goes to everyone with the killer (whoever hit us in the last
  10 s), and our state carries the DEAD flag, so our puppets die in the other games. 5 s later we come
  back with `NETWORK_RESURRECT_LOCAL_PLAYER` where we died (or at `spawnpoint`) and say `Respawned`;
  other games then make a new puppet. Deaths show on screen as "A killed B".
- **The world.** The server owns the time, the weather and whether ambient people and traffic are about.
  - `sixm-server --time 18:30 --weather rain --no-ambient --minute-ms 2000`, or typed into a running
    server: `time`, `weather <name|hex|none>`, `ambient on|off`, `world`, `players`, `objects`, `remove <id>`.
  - Weather names are hashed the way the game hashes names (joaat). `rain` works. Free roam starts on
    0x93874CE2 / 0x2ADBAD80, whose names aren't known.
  - The game's own clock is stopped and set to the server's every second: `_SET_MILLISECONDS_PER_GAME_MINUTE`
    doesn't hold in free roam (the clock kept running at a game minute a real second).
  - With ambient off, the game's people and traffic densities are set to 0 every frame.
- **Shared objects** (cars, `share`). The server keeps the list and each one's owner.
  - The owner's game leaves its vehicle to physics (and whoever drives it) and sends its state; other
    games push their copy along it like a puppet car.
  - Sitting in a copy's driver's seat asks for it; the server grants it within 15 m.
  - When the owner leaves, it goes to the player nearest it (or away if no one is left). When the owner
    is over 250 m from it, it goes to a player within 100 m of it.
  - A player driving their own shared car shows in the other games in that car's copy, not in a second
    puppet car.
- **Bots for one machine:** `bot ... --hit <id> --hit-every 3 --damage 20` swings at a player and hits them
  0.4 s later (as a game sends it), `--die-every 25`
  dies (killed by the `--hit` player) and respawns 5 s later, `--own-car` makes a shared car beside where
  it starts.

Checked live (one game, two bots):
- the brawler bot's hits took exactly 20 each off the player;
- the player died with the bot named as killer and came back 5 s later, twice;
- the bot's deaths killed its puppet, and each respawn made a new one;
- a 45-point hit on the bot's puppet reached the bot as 45;
- the car owner bot left and its car went to the nearest player;
- sitting in the car's driver's seat handed it to the game, which then drove it;
- a server started with `--time 12:00 --weather rain --no-ambient` turned the game to a rainy noon after the
  game reconnected by itself;
- larp-net tests cover hits, the world and handovers (11 pass).

Open:
- Real punches on a puppet in `CRIMINAL` landed and reached the bot (30, 30, 19, then 200 for the knockout).
  The swing replay (`Melee`, `TASK_MELEE`), the AI damage switch and the gentle fight clear are built and
  covered by the larp-net test, not yet checked live.
- The 168 weapon hashes are known (`tools/natives/weapons.txt`) and the player
  can equip one they carry (`SET_CURRENT_PED_WEAPON`), and `_GIVE_WEAPON_TO_PED_BY_DESCRIPTOR` gives one to any ped.
- TASK_GO_STRAIGHT_TO_COORD faulted again (title+0x13B42CF) 16 s after a respawned puppet started walking.
  Puppets fall back to being placed every tick for the rest of the run.
- A bot that is handed a car doesn't drive it (bots only replay paths).

## What the game's side rests on (see `larp-mod-api/natives/ours.json`)

- **Create natives are asynchronous.** CREATE_PED and CREATE_VEHICLE give back a promise, not the
  entity. FasterMP finds the new entity a frame later with GET_CLOSEST_PED or GET_CLOSEST_VEHICLE, by place
  and model, and excludes the player, its own entities, and whatever was nearest before.
- **Script class.** They are refused unless the calling script's class may own entities. larp calls
  every mod native as the story's thread, through its own run context, in arena 2 (`apps/larp/src/mods.rs`,
  `CurrentThread`).
- **Units.** Headings are radians in this build. Model hashes are 64-bit; vehicles are kind 5 in the
  model store and peds kind 6 (`mod probe models [kind]` lists them).

## Pitfalls found (and how they are handled)

- **Walking into things.** TASK_GO_STRAIGHT_TO_COORD walks a straight line: a spawn sent past a car
  walked into the car. `walk` and `walker` use TASK_FOLLOW_NAV_MESH_TO_COORD (`world::go_to_around`),
  whose settings go by pointer, not over the slots. The title loads their +8h and +48h as aligned
  16-byte vectors, so the settings must start 8 bytes past a 16-byte boundary; a 16-aligned buffer
  faulted (title+0x56DD013). Puppets keep the straight walk: they follow the sender's exact path.
- **GET_CLOSEST_PED leaves the player out.** Checks for "someone here" look at the player's position
  themselves, then ask GET_CLOSEST_PED for anyone else.

- **Deleting an occupied vehicle.** Deleting a vehicle with the player in it (it happened at a mod
  reload) corrupted the title's deferred-destroy queue, and the game faulted seconds later.
  `world::delete` now puts every occupant beside the vehicle first. Vehicles go a frame after
  DELETE_VEHICLE, so `del` says "deleting" and `list` drops them once gone.
- **A faulting task native.** TASK_GO_STRAIGHT_TO_COORD faulted once (title+0x13B42CF, the task record's
  empty +28h while replacing a ped's previous go-straight task) when re-given every 250 ms to an animal
  puppet. Puppets now re-task once a second, or sooner on a change of pace or direction or a growing
  error. If larp blocks the native for the run after a fault, puppets are placed every tick instead.
- **Cancel-unsafe reads.** larp-net read reliable messages inside `select!` beside the datagrams, and a
  read dropped half-way desynced the stream ("a message of 578036347 bytes"). Each stream is now read by
  a task of its own into a channel (`proto::reader`). The test `events_survive_a_flood_of_states` fails
  without the fix.
