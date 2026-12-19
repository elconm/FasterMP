# Hosting a FasterMP server

Reference: [server.toml](https://github.com/traidy2222/FasterMP/blob/main/docs/hosting/server-toml.md) · [Console and admins](https://github.com/traidy2222/FasterMP/blob/main/docs/hosting/admin.md) · [Updating](https://github.com/traidy2222/FasterMP/blob/main/docs/hosting/updates.md)

A FasterMP server is one program, `sixm-server.exe`. It needs no game, no GPU
and no account: a spare PC or a small Windows VPS will do. Players join it
from their game with sixm.

## 1. Start it

Download `sixm-server-p<N>.zip` from the
[releases](https://github.com/traidy2222/FasterMP/releases/latest), unzip it into
a folder of its own and double-click `start.bat`. The first start asks two
things:

```
Who should be able to join your server?

  1  home      - you, and people in your home
  2  friends   - private: people you send an invite code to, not on the public list
  3  everyone  - anyone: it goes on the public server list

1, 2 or 3 [1]: 2
Its name [my sixm server]: <server name>
```

Try a local join first. For friends elsewhere, check the server's reachability
message and the instructions in section 3. If Windows asks about network
access, allow only the network profiles you intend to host on.

Only have `sixm-server.exe`? Put it in a folder of its own and double-click
it: it asks the same and writes the rest.

**On Linux:** download `sixm-server-linux-x64.tar.gz` from the same release,
then `tar -xzf sixm-server-linux-x64.tar.gz && cd sixm-server && ./sixm-server`.
It asks the same questions. To run it in Docker instead, see section 9.

The window is the server's **console**: type `help` there. Close the window
or press Ctrl+C to stop it.

The folder then holds:

```
sixm-server/
  sixm-server.exe
  start.bat         # starts the server in a window
  server.toml       # the settings (made at the first start)
  admins.txt        # who may run admin commands
  resources/        # what makes your server's game: the chat and more
  sixm-server.key   # the server's identity, with sixm-server.cert
  HOSTING.md        # this file
```

Keep the `.key` and `.cert` files (back them up): players' games and the list
know your server by them. Don't share them.

`server.toml` has the rest: the player limit, the time of day, the weather. A
setting can also be given as a flag (`sixm-server --max-players 10`), and a
flag wins over the file; `sixm-server --help` lists them.

## 2. Who can join

Type one of these into the running server; it changes at once and is kept in
`server.toml`:

| | |
|---|---|
| `who home` | you, and people in your home |
| `who private` or `who friends` | also whoever you send your invite code to: `invite` shows it. Not on the public list |
| `who everyone` | also anyone: it is on the public server list |
| `who` | who can join now, and what is in the way if something is |

**On the same network:** look in **F8** for the local server. Discovery and
connection depend on network and firewall settings. Reach settings aren't a
player allowlist.

**Friends elsewhere:** type `invite` and send them the line it shows, such as
`connect <invite-code>`. They type it into the F9 console in the game.
The code stays the same for as long as you keep the server's `.cert` file, also
when your internet address changes, and it holds no address. Anyone who has it
can join, so send it to people you want there.

### A private server

For a server that only people you invite can find:

1. Choose **2** at the first start, type `who private` into the running
   server, or set `who = "private"` in `server.toml` and restart it.
2. Type `invite` and send friends the line it shows.

It isn't on the public list. If it was listed before, it is taken off when you
make the change. `private` and `friends` are the same setting, and the file
keeps it as `friends` when you change it in the console.

Private means not listed, not locked: there is no password. Anyone who has the
code or the address can join, also people who kept it from when the server was
listed. People on your own network still see it under F8.

**Everyone:** the public list appears under F8 and at
<https://sixm-servers.vercel.app>. It gives players the address your server is
reached at. How it looks there is in `server.toml`:

```toml
who = "everyone"

[list]
# Set an optional name and description here.
story = true      # listed twice: "(free roam)" and "(story mode)"
icon = "icon.png" # optional: a square PNG, 128x128, at most 16 KiB
```

The F8 browser shows the icon on the server's tile; without one it shows
the server's initials. The list site doesn't draw icons yet. The icon's rules
are in
[server.toml](../../docs/hosting/server-toml.md#server-icon).

### Fluxer sign-in

Players can sign in with their Fluxer account from the server browser (F8).
The game opens the browser, Fluxer asks the player to allow it, and the server
list (<https://sixm-servers.vercel.app>) finishes the sign-in: it asks Fluxer
who it was, revokes Fluxer's tokens at once, and gives the game a **pass**: the
Fluxer account and the player's FasterMP key, signed with the list's pass key. The
game stores it for up to 30 days. Only the disclosed **Join with Fluxer**
button on a pinned, required listing allows sharing, and only if the server
also asks in its challenge. This gives the server your account including
name and ID. Direct joins and automatic reconnects after reload should use
F8 instead for required servers. The list URL must use HTTPS; on Windows
the final exchange uses the system curl. Ordinary joins need neither.
Expired or rejected passes require signing in again.

A game server needs no Fluxer secret and asks nothing of Fluxer or the list:
it checks the pass's signature against the list's key, built into sixm.

- `[fluxer] required = true` (or `--fluxer-required`): only players with a
  pass get in. Others are refused with a reason that starts
  `Fluxer sign-in required:`, and their game offers to sign in. Listed with a
  `fluxer-required` tag. Players there play under their Fluxer name: the
  account's display name, or its username when that one is empty or blocked
  (by `names.txt` or FasterMP's own filter). The name a player chose in the game
  isn't used, and character names (`first_join`) aren't claimed.
- `[fluxer] trust = ["<key>"]` (or `--fluxer-trust <key>`): also take passes
  signed by another key (64 hex digits), for a list of your own that signs
  passes. The FasterMP list's are always taken. Whoever holds such a key can say
  that a player is any Fluxer account, also one of your admins: only add a
  key you trust that far.

A pass is checked when a player joins. One that expires while they play
doesn't put them out.

On required servers, resources see a signed-in player's account as `player.fluxer`
(`{ id, username, name }`; `id` is text). The other players there get only
the account's `id`: in F8's Players list, a player's name opens their Fluxer
profile (`https://fluxer.com/users/<id>`), to find them on Fluxer.

## 3. How players get in, and when they can't

A home router lets no one in from outside on its own. The server gets players
in two ways, by itself, and either is enough:

1. It asks the router to open the port (UPnP, as game consoles do), and closes
   it again when it stops.
2. Where the router won't, the public FasterMP server introduces each player to
   you: it tells your server and their game where the other is, both write to
   each other at the same moment, and both routers then let them through. The
   game connects to your server **directly**; the public one carries none of the
   play, and can't stand in for yours (games check your certificate).

When discovering its public address, the server asks a STUN server
(Cloudflare's, then Google's) which address it has outside, and can advertise
the result through the listing service. `who home` doesn't publish a listing
or advertise a friends invite.

`who` says what is in the way, if something is:

- **A strict network, or a shared address** (some mobile and office internet
  providers): the second way fails when both sides are strict. Turn on **UPnP**
  in your router's settings, or forward **UDP** (not TCP) port 30120 to this PC
  there. If your provider puts several homes behind one address, ask them for a
  public IPv4 address.
- **If neither helps,** a tunnel that supports UDP, such as playit.gg's, can forward to
  `localhost:30120`. Put the endpoint it supplies under `[list]` in
  `server.toml`, for example `public = "example.com:12345"`. An IPv6 address
  goes in brackets: `public = "[2001:db8::1]:12345"`.
- **Still no connection:** check the firewall for the profile and UDP port
  you intend to serve.
- **Only some friends can't:** check their exact refusal against the
  [player troubleshooting guide](https://github.com/traidy2222/FasterMP/blob/main/docs/players/troubleshooting.md).

On a rented server (a VPS) there is no router to ask: set `open_port = false`
and let UDP 30120 through its firewall.

## 4. How players join

In the game, with FasterMP loaded: **F8**, and pick a server. Or in the F9
console, `connect` with an invite code (`connect <invite-code>`) or an
address (`connect 203.0.113.10:30120`).

From the website: the **Join** button opens the game, once a player has run
`sixm-server links install` once.

### Optional first-join setup

Use a server and client that support first-join onboarding. Set
`first_join = true` at the top level of `server.toml` (before `[list]`), or
pass `--first-join` to the server. It is off by default. Listed servers
advertise the setup in both Free Roam and Story Mode. Updated clients show
the welcome card and starter commands in the F8 browser. Players who join
directly can set a name with `name <name>` in F9 and reconnect if refused.

Names are checked on the server, case-insensitively across both modes.
A name stays claimed by the player's verified installation identity after
they leave. Successfully joining with a different valid, available name
releases their old name. Players still using a default name must pick one
before joining, so announce that change before enabling this on a public
server.

Back up the registry next to the server identity files (normally
`sixm-server.character-names.json`). It's server-only data; don't publish
or share it. A missing registry starts empty. An unreadable or corrupt
existing registry stops startup, and failed writes refuse the join rather
than silently losing a claim. Test with a separate local server folder
before enabling this on your live server.

## 5. Admins

An admin may run the restricted commands (such as `/say`, or any your
resources make restricted). With the player in the server, type into the
console:

```
players
admin add #1
admin
admin remove #1
```

`admin add` saves the player's key in `admins.txt`, so they stay an admin
across restarts and name changes. On a server that requires Fluxer, it saves
a signed-in player's Fluxer account (`fluxer:<id>`) instead, so they are an
admin from any PC they sign in on; see
[Admins by Fluxer account](../../docs/hosting/admin.md#admins-by-fluxer-account).
The console itself can always run everything.

## 6. The console

| | |
|---|---|
| `who`, `who home`, `who friends`, `who everyone` | discovery and reach settings |
| `invite` | the line to send a friend |
| `players` | who is in |
| `admin`, `admin add <player>`, `admin remove <player>` | admins |
| `time 18:30`, `weather rain` (fades in over 30 s), `weather instant rain`, `weather none`, `ambient on\|off`, `world` | the world |
| `anticheat`, `anticheat off\|log\|kick` | opt-in server-side god mode anticheat (`log` records `ev=anticheat` triggers and near-misses without kicking; `kick`/`on` kicks); admins and resource-exempt players bypass it (`anticheat = "log"` or `true` in `server.toml`, or `--anticheat [log\|kick]` at start) |
| `objects`, `remove <id>` | the shared cars and objects |
| `resources` | the resources and whether they run |
| `start <name>`, `stop <name>`, `restart <name>`, `refresh` | run them; `restart` after editing one sends players the new version at once; `refresh` looks for new folders |
| `restart`, `restart now`, `restart cancel` | restart the whole server after telling everyone (30 s, or `restart 5m`), on the latest release if it is newer ([how](https://github.com/traidy2222/FasterMP/blob/main/docs/hosting/updates.md#restart-from-the-console)) |
| anything else | a resource's command, as the console: `say hello` (the chat's) |

### Optional local dashboard

If you prefer a browser, [SixAdmin](https://github.com/rpScripts/SixAdmin#run)
is a separate community tool. It starts the stock server,
reads its console output and sends commands to manage players and resources.
Stop any running copy first. Don't run it alongside another process manager
for the same server.

Keep the panel on the host computer. Treat operator access like access to
the server console. Even with a limited command set, an operator can stop
the server or ban players. Use a [viewer or moderator login](https://github.com/rpScripts/SixAdmin#team-access)
for narrower access. Panel roles are separate from in-game admin rights.
The panel's restart button runs the same executable again, without
the update check that the server's own `restart` command performs.

## 7. Your own resources

A resource is a folder in `resources/`: a small `resource.toml` and Luau
scripts. Server scripts run on the server; client scripts are sent to every
player who joins and run in their game. Chat is one, and the place to start
from: copy `resources/chat` to `resources/mychat` and change it. Then in the
console: `stop chat`, `refresh`, `start mychat` (duplicate command
registrations can conflict). Set `autostart = false` in the old one's `resource.toml`, so it
doesn't start again with the server.

A new server has these:

| | |
|---|---|
| `chat`, `voice`, `roster` | text chat, nearby voice, the player list (with a button to mute a player) |
| `car`, `peds` | `/car` and `/dv`; the spawn menu (F3 or `/ped`) |
| `playerblips` | nearby players on the radar and map (`/blips on\|off`) |
| `world` | `/time` and `/weather` for admins |
| `save` | players come back where they left, as the ped they were |
| `traffic` | players near each other see the same moving cars |
| `bug`, `crash`, `flight`, `stats` | `/bug`, and crash and stutter reports, into the server's log |

To turn one off for good, set `autostart = false` in its `resource.toml`.
Deleting its folder works too, but `sixm-server init` (which Docker runs at
each start) puts a missing default one back.

See the [script reference](https://github.com/traidy2222/FasterMP/blob/main/docs/modding/reference.md) for exposed APIs
and resource limits. Script sandboxing limits access; it is not a safety
guarantee. Only join hosts and run resources you trust.

## 8. Versions

A server and the games joining it must run the same FasterMP protocol. A game of
another version is refused with the reason: "your FasterMP is older ... update
FasterMP", or "this server runs an older FasterMP ... it needs updating". The list
shows a server of another version as such.

Within that protocol, everyone plays on the server's own build
(`same_build`, on by default). A game on another build, newer or older, is
turned away with "This server runs SixM build …, yours is …". It then gets
the server's build by itself, tells the player what it is doing, and joins
again. That takes about a minute. The game stays on that build while it plays
on your server, and goes back to the latest release when it joins a server
that takes any build. A player who turned updates off is told why they can't
join. Startup prints the rule in force as a `builds:` line.

So after you update the server, players follow at their next join. And if a
new release is out before you have updated, players come down to your build
instead of being locked out. A game never goes back further than build 193,
the first one that can do this.

To let other builds in, set `same_build = false`, or choose the oldest build
you welcome with `min_build` (that turns `same_build` off unless you set it
too). `min_build` defaults to the build shipped with the server; set it lower
to welcome older games, or to 0 to turn the build check off. Higher settings
are capped at the server's build. `old_builds = "warn"` then lets older games
in with one private update message (F9, also in chat if running), and
`old_builds = "refuse"` shows the same advice and turns them away before
loading anything. Set these before `[list]`, or use `--same-build`,
`--min-build` and `--old-builds`. Missing builds count as another build, or
as old, including tools; `sixm-server bot` reports its own release. Builds
are self-reported, not proof of who is joining.

Building a release? Raise `larp_net::BUILD` with the mod's `update::BUILD`.
The mod tests fail if the numbers differ.

`restart` in the console updates the server program by itself when the
latest release is a newer build, and keeps the previous program to fall back
on. A newer build also updates the default resources, except files you
changed: their new versions wait in `resources/.new/`. Follow
[Updating a server](https://github.com/traidy2222/FasterMP/blob/main/docs/hosting/updates.md) for what it does, and for the stop,
backup, resource update and restart order when updating by hand.

## 9. On Linux, in Docker

`apps/sixm-server/docker/` builds the server for Linux and runs it in a
container: for a rented server or a box that is always on. From the
repository's root, on the machine that will run it:

```
git clone https://github.com/traidy2222/FasterMP.git sixm && cd sixm
mkdir -p apps/sixm-server/docker/data
sudo chown 10001:10001 apps/sixm-server/docker/data   # the container's user
docker compose -f apps/sixm-server/docker/compose.yml up -d --build
```

**Or pull the ready image.** Every release is also published as
`ghcr.io/traidy2222/fastermp-server`, tagged with the release (`p11.NNN`);
`latest` always points at the newest release, so the machine needs no clone and no build:

```
docker pull ghcr.io/traidy2222/fastermp-server:latest
mkdir -p data && sudo chown 10001:10001 data   # the container's user
docker run -d --name sixm-server --restart unless-stopped -it \
  -p 30120:30120/udp -v "$PWD/data:/data" \
  ghcr.io/traidy2222/fastermp-server:latest
```

The rest below is the same, with `docker restart -t 15 sixm-server` for the
compose restart line; update with `docker pull`, then `docker rm -f sixm-server`
and the `docker run` line again (`data/` is kept). Pin a release with its tag
instead of `latest`.

The first build takes some minutes. The first start writes `server.toml`,
`admins.txt` and the resources into `apps/sixm-server/docker/data/`: change
`who` and the `[list]` part there (a rented server has no router to ask, so
set `open_port = false`), then
`docker compose -f apps/sixm-server/docker/compose.yml restart -t 15`. Let UDP 30120
through the machine's firewall (`sudo ufw allow 30120/udp`, and any firewall
in your provider's panel).

| | |
|---|---|
| `docker attach sixm-server` | the console (`who`, `invite`, `players`, `admin add`): leave it with Ctrl+P then Ctrl+Q. Ctrl+C there stops the server, but `restart: unless-stopped` starts it again straight away |
| `docker logs -f sixm-server` | what it says |
| `docker compose -f apps/sixm-server/docker/compose.yml restart -t 15` | restart it; it gets 15 s to leave the list cleanly |
| `restart` in the console | restart it after telling players, on a newer release if there is one for Linux (downloaded into `data/server-update/`); the restart policy brings it back, then `docker attach` again |
| `docker compose -f apps/sixm-server/docker/compose.yml stop` | stop it until you start it again (`... start`), also after a reboot |
| `git pull`, then the `up -d --build` line again | update it; `data/` is kept |

Every start runs `sixm-server init`, which writes what is missing and, on a
newer build, updates the default resources you haven't changed. Your
`server.toml`, `admins.txt`, saved data and edited resource files are kept
(new versions of edited ones go to `data/resources/.new/`). The
server makes its key and certificate (`sixm-server.key`, `sixm-server.cert`)
in `data/` on its first start and reuses them after. Keep `data/` backed up:
the key and certificate are your server's identity.

The container runs as user 10001, which must own `data/` and everything in
it. A file written there as root (a key copied in with `sudo`, say) stops the
server with "Permission denied": `sudo chown -R 10001:10001 apps/sixm-server/docker/data`.
`restart` downloads newer builds into `data/server-update/`. The entrypoint
runs one only when it is newer than the image's own build and starts.
Delete that folder to go back to the image's build.

## 10. On Linux, without Docker (systemd)

`apps/sixm-server/systemd/sixm-server@.service` runs one server per folder
under `/srv/sixm`, as the user `sixm`; `sixm-server@one` is the folder
`/srv/sixm/one`. A release ships a Linux build from build 195 (the tarball in
section 3), or build the server from this repository (as part 9 does in
Docker). On the machine:

```
sudo apt-get update && sudo apt-get install -y build-essential git curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
. ~/.cargo/env
git clone https://github.com/traidy2222/FasterMP.git sixm && cd sixm
cargo build --locked --release -p sixm-server
```

Then, still in `sixm`:

```
sudo useradd --system --user-group --home-dir /srv/sixm --shell /usr/sbin/nologin sixm
sudo install -d -o sixm -g sixm /srv/sixm/one
sudo install -o sixm -g sixm -m 755 target/release/sixm-server /srv/sixm/one/
sudo cp apps/sixm-server/systemd/sixm-server@.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now sixm-server@one
```

The first start writes `server.toml`, `admins.txt` and the resources. Change
`who` and the `[list]` part in `/srv/sixm/one/server.toml` as in part 9, then
`sudo systemctl restart sixm-server@one`. For a second server, a second
folder (`/srv/sixm/two`: the two `install` lines and `enable --now
sixm-server@two`) with its own UDP port in `bind`. Each start runs
`sixm-server init`, which only writes missing files.

| | |
|---|---|
| `journalctl -u sixm-server@one -f` | what it says |
| `sudo systemctl restart sixm-server@one` | restart it; `systemctl stop` and `restart` stop it cleanly, off the list first |
| `sudo systemctl disable --now sixm-server@one` | stop it, also after a reboot |
| in `sixm`: `git pull`, the `cargo build` line, `sudo systemctl stop sixm-server@one`, the `install ... target/release/sixm-server` line, `sudo systemctl start sixm-server@one` | update it |

A service has no console: add admins in `admins.txt` (part 5) and restart.
Run the program in a terminal instead when you need the console.

## Troubleshooting

- **People outside can't join:** part 3.
- **"UDP port 30120 is in use":** another server runs on this PC; this one
  takes the next free port by itself.
- **`not listed:`** the reason follows. The list only takes servers whose
  heartbeats it can trust (signed by the key). `403 ... not accepted on this
  list` means the list's maintainers have blocked the server (its address, key,
  name or tags); it still runs and players can join it by address. Ask the
  list's maintainers if you think that's a mistake.
- **A resource didn't start:** the console says why (a script error, with its
  line). Fix it and `restart <name>`.
- **A misspelt setting:** the server refuses to start and names it.

### Check an installation without starting a server

- `sixm-server --version` prints the build, wire protocol and source commit (or `unknown` for an archive with no Git metadata).
- `sixm-server --check-config` checks `server.toml`, or the file named by `--config`, plus the configured resource directory. Exit 0 means no declaration errors were found; exit 1 prints the problems found. It reads `bind` as the start does (a name is looked up; no port means 30120), but does not bind, update, write files, start a resource or check what a script does at runtime. A FiveM manifest is read with the normal bounded manifest-only interpreter.