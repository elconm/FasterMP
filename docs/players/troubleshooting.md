# Troubleshooting FasterMP

Start with the first thing that goes wrong. **F9** below means the
FasterMP console, not chat. A fresh Neo launcher profile uses **Home** for
the browser and **F8** for the console. **Ctrl+Shift+F8** opens the
recovery console even if you've changed the keys.

## No menu, or the game closes

1. Confirm the runner starts the intended game with mods enabled. With
   the launcher, check its printed runner, game and mods folder. For a
   [manual install](getting-started.md), check both DLLs in the folder
   actually scanned. An old top-level host or nested `sixm/sixm.dll` can
   take priority. Close the game before correcting copies.
2. Check **sixm-host.log** for this launch. `host: DLL loaded` and
   `client found; waiting for the title and TLS patches` are intermediate
   steps. Look for `host: installed` or a runner that owns FasterMP
   initialization itself (`existing mod API v4 runner`). Neither proves
   gameplay works. In game, try F9 `update` for a running client build,
   then `menu classic` if the graphical browser won't open.
3. `host: not installed`? Read the rest of the line. `FasterMP client missing`
   or `SIXM_CLIENT_DLL must name an existing absolute sixm.dll path`:
   check the files and configured client path. If the title file isn't
   named, isn't readable or says `not a PE file`, check the selected game
   executable. `unsupported title build`, image and TLS patches not ready
   within five minutes, incomplete API v4, or `larp is older than this
   mod's larp-mod-api; not started`: check [runner support](../../mods/sixm/INSTALL.txt).
   Copying another DLL alone won't make an incompatible port work.
4. If the game closes, note whether this happened on launch, on joining
   or in play. Keep the latest logs before another attempt. Don't assume
   a disconnected session proves a crash. See [reporting](#reporting).

## The browser opens but I can't join

Check F9 for the full reason after `refused:` or `disconnected:`. The
browser shortens some reasons or shows an action instead. A refusal is not a timeout. Below, numbers, addresses
and server-supplied details vary.

The browser closes when you select Join, and opens again with the reason
if the join doesn't get through. If a browser join ends, select Join again
after checking the cause. If an
established connection drops, FasterMP may be trying again already. Check
`players` in the console before rejoining. Use `disconnect` to stop retries.
The server you are in shows Disconnect in the browser instead of Join: it does the same.

### Host access and resources

| Message or symptom | What to do |
|---|---|
| `Invite only` or `This server is for invited players only.` | Ask the host to check your invitation and their list. This does not prove you were banned or that the list loaded correctly. |
| `Banned:` | Read the reason in the console. Contact the host privately. Changing your name won't restore access. |
| `its files don't match their hash; not run` or `resource <item> not run` | You can be connected without that feature. Tell the host which resource failed. Don't replace files or disable checks. |
| Joined but an expected command is missing | Ask the host if the resource is running and available to you. A missing command alone doesn't prove a failed download. |

### Name or capacity

| Message | What to do |
|---|---|
| `no name`, `give a name`, `Enter a valid character name.`, `Enter a valid name (not Player or Unnamed).` or `Choose a valid, non-default character name.` | Run `name unnamed` in F9 and close the console to reopen setup. |
| `Character name required: choose 3-16 characters; use letters, numbers, spaces, _ or -.` or `Start/end with a letter or digit; no double spaces.` | Use 3–16 ASCII characters, with punctuation or single spaces only inside. |
| `Character name required: that name is not allowed. Choose another.`, `That name is not allowed. Choose another.` or `that name is not allowed; choose another` | Pick a different name that meets the rules. |
| `Character name taken: choose a different name.` or `Name already taken. Try a different name.` | Another identity holds that name. Changing capitalisation alone won't help. |
| `Could not save that name on this PC.` | Check the local profile's write permissions and free space. |
| `Character name registry unavailable. Try again later.` | Host-side saving failed. Tell the host and wait. |
| `the server is full` | Wait for a slot or choose another server. |

### Version and mode

| Message | What to do |
|---|---|
| `your sixm is older than this server's (protocol …, the server …): update sixm` | Update your client. |
| `this server runs an older sixm (protocol …, yours …): it needs updating` | The host needs to update. |
| `Runs protocol … (yours is …)` or `… speaks protocol …, this game …` | The lower protocol needs updating. Refresh the list after that. |
| `Your SixM (build …) is older than build …`, sometimes without your build | This can be a warning **or** a refusal. Leave to allow an automatic update or type `update now` in F9, then restart. Verify the loaded build with `update`. |
| `This server runs SixM build …, yours is …` | The server lets in only its own build. FasterMP gets that build by itself, shows the download, reloads and joins again: wait about a minute. If it says updates are turned off, turn them on in FasterMP's settings. If it says to restart the game, restart and join again. See [updates](../UPDATES.md#when-a-server-runs-another-build). |
| `Protocol matches` | This checks only the network version, not build policy, invitations or available places. |
| `That server runs another version of sixm` | Compare the two protocol numbers in the listing or console; the lower one needs updating. |
| `Select Join first to review the mode switch.`, `no switch to confirm (menu enter first)` | Select the server again and review the reload prompt before confirming. |
| `already switching` or `couldn't switch here. Restart the game to play …` | Wait for the current switch; if it failed, restart and check `story`. |

### List, address and trust

| Message | What to do |
|---|---|
| `The server list could not be read`, `the server list:`, `the list:`, `the list said …` or `the read stopped` | Check your connection and the list URL with `site`. Retry `servers`. A list failure doesn't mean the game server refused you. |
| `That server is no longer listed. Try refreshing.`, `no server to choose` or `no server …` (use `servers` to list them) | Refresh and select again. List numbers can change. Check filters including **Hide full**. |
| `Enter the address as host:port.`, `That host name is not valid.`, `The port is a number from 1 to 65535.` or `no address` | Use the host's exact address, like `example.com:30120`. No URL prefix. Check spelling and name resolution. Use F9 `connect` for an invite code. |
| `A fingerprint is 64 letters a-f and digits.` or `the fingerprint is 64 hex digits` | Get the complete fingerprint from the host, not the browser's shortened display. |
| `the server's certificate is …, not the listed …`, `the introducer named another server` | Stop and confirm the listing and fingerprint with the host. Don't drop the check to get in. |
| `the signature does not match the key` (server: `bad signature`), `key:`, `could not make a key`, `it is there but can't be read, and is left as it is` or `no new key is made, as files here can't be locked` | Close duplicate instances. Check the profile is readable, writable and supports file locking. Preserve `identity.key`; never post it or replace it with another person's file. |

### Connection drops or never completes

| Message | What to do |
|---|---|
| `no answer in 15 s` or `No reply in time` | Confirm the host and port and check your connection. This doesn't prove that a firewall blocked you. |
| `the server didn't answer: it may be off, or a router isn't letting you through`, `timed out` or `connection lost` | The console line names the server. A server you never got into is tried 3 times, then the game stops (often the last server, joined by itself at start, is gone). Pick a server with players in the list (F8). If none of them answers, your network is the cause: let `larp.exe` or your runner through the firewall (FasterMP uses UDP) and turn off a VPN. Otherwise ask whether the host is online and check the UDP port (default 30120). |
| `the introducer is not on the server list`, `the introducer didn't answer`, `the introducer: …` or `our own internet address could not be learnt` | The service that helps connect by invitation couldn't complete its part. Retry later or ask for a verified direct address and fingerprint. |
| `that server isn't running, or isn't open to others` | Check the invite and ask the host about availability and visibility. |
| `the same player connected again` or `replaced` | Another connection took over this identity. Check for a second running instance. |
| `kicked: …` | Read the host's reason. Ask the host before trying again. |
| `closed`, `bye` or `the server closed the stream` | Check for a deliberate disconnect, reload or server shutdown. Rejoin when it's available. |
| `tls:`, `protocol:`, `message:`, `expected a challenge, got …`, `challenge not hex`, `expected a welcome, got …` or `the introducer said …` | Verify endpoint and versions. If it repeats, report the exact error privately with sensitive values removed. Host-side `no hello`, `no proof` or `no randomness` also mean the join didn't finish. |
| `refusing …: … bytes (limit …)` or `a message of … bytes` | A network message exceeded its limit. Give the host the message type and sizes; retry after the host checks the server. |

For variable Windows, network and script errors, keep the specific text
after the prefix. The fixed reasons above come from the [client](../../crates/larp-net/src/client.rs),
[server](../../crates/larp-net/src/server.rs), [name checks](../../crates/larp-net/src/character_names.rs)
and [connection service](../../crates/larp-net/src/meet.rs).

## Connected, but nobody is visible

Story Mode isn't a connection failure. To meet friends in Free Roam,
select their Free Roam listing and confirm the mode change only when
ready to reload. A long load can cancel a pending join; once the world
is visible, check `players` and select the listing again if needed. A direct address does not carry that listing's mode.

Compare `/players` with `/roster` and F9 `players`. Check the zones in `/players` and F9
`story` on both clients. Wait for story cutscenes to end. Free roam
normally uses 0, story uses 1. If both in free roam but in different
zones, ask an admin to use `/zone #id 0`. If you turned player copies off, use F9
`puppets on`. `/blips on` affects markers, not who shares your zone.

## Other players jump or stutter

Each other player is played a little behind what their game sent, so their
copy moves between real states. A player with a poor or uneven connection,
or a game running under 20 fps, is played later than the rest (up to a
quarter of a second): smoother, but a little behind. If someone's copy
still jumps, report it with their ping and frame rate. To compare with the
old fixed timing, start the game with the environment variable
`SIXM_PEER_DELAY=0`.

A copy in a vehicle is also driven at its owner's real-time speed. A game that runs below real time (under about 15 fps, in slow motion) moves its cars less far per second than their velocity says; driven at that velocity as it came, its copies ran ahead of where they were shown, and on a slow game every copy fell behind, until they were put back in place. `SIXM_REAL_TIME=0` turns this off.

## No sound or microphone

Check Windows' default input and output devices. If you have more than
one microphone, choose the one to talk through under Settings, Voice
chat, **Input device**. For FasterMP voice, check
`voice status` in F9. `This server isn't running the voice resource.`
means the host must enable it. Otherwise try `voice on`, check levels and
mutes, stand close together in the same zone, close F9 and other menus,
focus the game and hold the talk key. An idle device isn't necessarily
unavailable. `voice diag` starts a 30-second check: close the console and
speak normally. It sends counts to the server, not an audio recording;
normal voice still goes to listeners. This doesn't test the game's own sound.

## Menu too small or controls dead

In the egui browser use Ctrl and + or −, or Ctrl+0 to reset the size.
F9 `ui size 125` sets 125%. If it says `ui: egui is not in use`, that
setting can't resize this interface. Close chat or key capture first.
For stuck web UI focus, use Ctrl+Shift+F8, type `nui release`, press
Enter, then Esc. Check `bind` or [reset controls](playing.md).

## No update

- `updates are off (no-update.txt)`: if you want automatic checks again,
  close the game and remove that marker from the FasterMP data folder.
- `no newer build advertised`: compare the running build with the host's
  requirement. For `next manual check in …` or `not checked: …; retry in …`,
  wait for the indicated time. Don't install a download that failed verification.
- `sixm.dll: … after … of … bytes; the next try goes on from there`: the
  download was cut off. Nothing is lost: the next check fetches only the rest.
- `your antivirus took the new file away`: the old build still works. Allow
  the folder that holds `sixm.dll` in your antivirus, then `update now`.
- `build … is installed; restart the game to use it`: restart the game.
- `build … ready; not installed while the server you play on runs build …`:
  that server lets in only its own build, so FasterMP stays on it. It updates
  again when you join a server that takes any build, or with `update now`.
- `FasterMP couldn't get build … for this server`: join the server again to
  retry. `no release with build … was found` means that release was taken
  down: ask the host to update the server.
- `build … ready`: disconnect or explicitly request `update now`. If you
  close the game instead, it is installed at the next start.
  `still staged; could not replace files` or `sixm.dll is not in the mods'
  folder`: check the active mods path and write access. If needed, close
  the game and reinstall the player package. `written to disk` isn't proof
  the new DLL loaded. Restart and verify with `update`.

## Reporting

The bundled host normally uses `%LOCALAPPDATA%\larp\mods-data\sixm`
for settings. Open `%LOCALAPPDATA%\larp\logs` for available `run-*.log`,
`crash-*.txt`, `sixm-flight.txt`, `sixm-flight-prev.txt`, `sixm-spawn.log`
and `sixm-spawn-prev.log`. Manual host startup logs are beside the host DLL.
The Windows launcher sets a profile-local data root (Neo defaults to its
own `Local`) and places `sixm-launcher.log` and `sixm-host.log` in that
root's `larp\logs`. Check the path printed at launch.

Include your loaded FasterMP build, host's server build if known, runner and
game versions, story/free roam and zone, keyboard or controller, what you
did, what you expected and what happened instead. Include the exact error,
time and whether it repeats. For an in-game issue, `/bug` followed by a
short description goes to **that server**. Read [privacy](privacy.md)
before sharing more. Remove names, addresses, keys, private messages and
personal paths from excerpts; don't send your whole profile.
