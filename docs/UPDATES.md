# Updates, and turning them off

FasterMP updates itself. About once a minute, and at load, the mod asks the latest GitHub release for a
newer `sixm.dll` that is signed with the release key. A good one is written over the `sixm.dll` in the
mods folder, and the host reloads it as it does any changed mod. An automatic install waits while you
are connected to a server. It also waits until the screen has faded in and the mod has been loaded for more than a minute.

## Slow connections and closing the game

The new `sixm.dll` is tens of megabytes. Its download has no time limit; it ends only when nothing arrives
for 30 seconds. A download that was cut off goes on from where it stopped, at the next check or the next
start of the game.

Downloads are kept in the `update` folder of the mod's data folder. A finished download stays there, with its
signature, until it is installed. So if you close the game while connected, the build that was ready is
installed at the next start, before the game joins your last server. The signature and the file are checked
again before that. It is safe to delete the `update` folder: the next check fetches what it needs.

At the start, the game waits with joining your last server while an update is on its way: for as long as
the download keeps coming, up to two minutes, and it shows how far it is. After that it joins, and the update
is installed when you leave the server or start the game again.

If the game keeps running on the old build after an install, the mod says "FasterMP build … is installed.
Restart the game to use it." Your runner didn't load the changed file by itself.

If the mod says "your antivirus took the new file away", the old build is still in place and still works.
Allow the folder that holds `sixm.dll` in your antivirus, then type `update now` in F9.

## When a server runs another build

A server can let in only games on its own build. If yours is another one, newer or older, FasterMP changes to
the server's build by itself:

1. The join is refused and FasterMP says "This server runs SixM build …, yours is build …. Getting build … now".
2. It downloads that build from its release, signed with the release key like any update, and shows how far
   the download is.
3. It puts the build in place once the game has settled (within a minute), reloads, and joins the server again.
4. It says "FasterMP is now build …, the build your server runs".

After that FasterMP stays on the server's build, even when a newer release is out. The newer build is still
downloaded and kept; `update` in F9 says "not installed while the server you play on runs build …". FasterMP
follows the latest release again when you join a server that takes any build, after three days without
playing on that server, or when you type `update now`. The launcher leaves FasterMP alone for the same time when
it starts the game; run with `--install-only` it puts the latest release in, which also mends a damaged
`sixm.dll`. The download of the server's build is removed once that build is in place.

FasterMP does not change its build when updates are turned off: it tells you so, and you can turn them on or pick
another server. It never goes back further than build 193, and after two changes in a row it waits a few
minutes before it does another by itself. If your runner doesn't load changed mods, FasterMP says "Restart the
game to use it": restart, then join the server again.

## In the game (F9 console)

| Command | What it does |
|---|---|
| `update check` | Requests a check, not a manual install. Automatic updates still apply. |
| `update now` | Requests installation of a verified build, even while connected. Disconnect first to avoid a reload during play. Also ends staying on a server's build. |

## Turning automatic updates off

Create a file named `no-update.txt` in the mod's data folder (the folder the host gives FasterMP for its
saved settings; it sits beside the `larp_freemode` folder if you have one). Its contents don't matter.
Delete it to turn updates on again. With it present the mod says "updates are off (no-update.txt)".
It also keeps FasterMP from changing to a server's build.

This is meant for loaders and launchers that pin each mod by checksum: they can write the file when they
install FasterMP so a pinned set of files stays the same.

## Settings that loaders can use

| Variable | Effect |
|---|---|
| `LARP_MODS` | The folder holding `sixm.dll`. The updater writes the new file here. A bridge host sets it to the mod's own folder. |
| `LARP_SIXM_UPDATE` | Where to look for releases, in place of the default. |
| `LARP_SIXM_UPDATE_EVERY` | Seconds between checks, in place of the normal 45 to 75. |

## What an update does not do

The [updater](../mods/sixm/src/update.rs) checks the signature before installation. This page is about
the player's mod; a server host updates the server by downloading the new `sixm-server` zip from the release.
