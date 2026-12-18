# FasterMP 195

Our biggest update yet: custom maps and models, server sounds, gestures, voice effects, new admin commands, a pile of scripting tools and about +7 fps online. 85+ pull requests from 13 people built it. **Servers should move to 195 too:** a server with `same_build` (the default) lets in only its own build, and games on an older build update themselves.

## 🗺️ Maps and custom models
- **Map files:** a server places objects and hides stock parts, the same in every player's game.
- **Whole maps:** up to 32,768 objects per resource (131,072 in a game). Only the ones near you are placed, so a big map stays fast. We tested 60,000 objects over 8.5 km.
- **Your own models (experimental, off by default):** a resource can swap a stock part's shape for its own, live, with no restart.
- **Server models:** a resource's own shapes show in every player's game.
- **Bigger parts:** a custom part can have more triangles than the stock part it replaces and reach outside its box, and large parts no longer vanish at the edge of the screen.
- **Steadier custom models:** safer loading and unloading, and faces that don't fit are never stretched.

## 🔊 Sound and voice
- **Server sounds:** servers stream their own sounds to players. Only FasterMP's own checks read them.
- **The download question:** the browser asks before a server sends you files, so you know what you get.
- **Voice effects:** voices heard over the radio or a phone sound like a radio or a phone.
- **A second radio key:** two radio nets, each on its own key.
- **PS5 voice:** talk through the DualSense mic and hear voice on the TV (opt-in).
- The F11 voice range map is gone. Scripts can still see who is talking (`voice.talking`).

## 🙋 Players
- **Gestures:** ask a nearby player to hold hands or kiss in free roam. Don't want to be asked? **Settings > General > Let players ask me for gestures**.
- **Grabs and punches:** grab playback and punch knockback work again on both players' screens.
- **Animations play:** a script's animation plays instead of freezing on its first frame, and walking keys follow your keyboard layout (ZQSD on a French keyboard).
- **Shooting into cars:** a drawn gun makes the people in cars shootable.
- **Shots replay only for guns:** a thrown bat no longer shows up as a pistol shot.
- **Chat swear filter:** **Settings > General**, on your screen only. Others see what was typed.
- **God mode** heals you to full when it is switched on.

## 🚓 Police and the world
- **`cops = false`:** no police of the game's own in free roam.
- **Wanted levels for servers:** a highest wanted level, zone overrides, arrest hooks and more for police scripts.
- **Traffic cleanup:** clears stuck traffic and abandoned cars on busy servers. Off until a server turns it on.
- Free roam keeps you in the player group, so the world treats you like a player.

## 🛠️ Admin commands
- **`/tp x y z`:** straight to a place, with `~` for where you are. In a car you share, you get out first; alone, the car comes along.
- **`/clearwanted`** ends a chase, and **`/neverwanted`** keeps the police off you.
- **`/kill`** respawns a player.

## 🧩 For scripters
- **Cars:** a car's grip, the engine kept off when a driver sits down, `car.horn()`, and doors opened and synced for everyone (`SixM.SetDoorOpen`).
- **Lights and effects:** `light.set` puts a light on a car or a place; screen effects and colour filters.
- **Map marks** choose their colour.
- **Players:** `player(id).ping` and `GetPlayerPing`; `player_left` says why someone went.
- **Placed people** show only once dressed, never beside the one they replace, and a stopping resource takes its outfits with it.
- **FiveM layer:** distance and random helpers, max health, `fluxer` identifiers, `GetConvar` from server.toml, and an id that is nobody finds nobody.
- **Discord:** a server can show its own name and words in players' Discord status.

## 🖥️ For server owners
- **Linux server:** a signed Linux build is attached to the release when it builds, and the updater fetches it.
- **Docker image:** `ghcr.io/traidy2222/fastermp-server`, built for each release from now on.
- **IPv6:** `public` takes an IPv6 address in brackets.
- **Safer under load:** one address starts at most 16 handshakes at once, and a full table still lets new players in.
- `--check-config` reads `bind` as the start does.

## ⚡ Performance
- **About +7 fps online:** the shared world is copied once a frame, and copying it went from 3 ms to 0.05 ms.
- FasterMP's work runs once per game frame, and `costs` shows what it takes.

## 🌐 Server list
- **New home: https://fastermp.app**
- Built for the growth: fewer heartbeats and longer caching.
- Server icons in the F8 browser, and fixes for listing addresses and emoji.

## 🐛 Fixes
- F8, F3 and the player list open and close on every press.
- Noclip gives you back free, and a failed show is tried again.
- PS5 bridge: held buttons and the mic chord through reconnects.
- Many crash and stability fixes.

## 💜 Thank you
Andy-P4, Bl4ckk01, CrNet0, Doodoocaca, PocketYogurt, TeamViceM, TideOPL, Xeltax, apkreader, bell-jo, elconm, gabrieldarocha, and everyone who tested and reported bugs.
