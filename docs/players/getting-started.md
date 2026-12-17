# Join your first FasterMP server

You need a PC running Windows, or Linux through Proton, an installed game
and a compatible Larp runner with native DLL mods enabled. FasterMP includes
neither the game nor Larp.
A runner that can load a DLL may still lack the features needed to play.
Check the [install notes](../../mods/sixm/INSTALL.txt) for runner limits.

On Linux, players report VODKA under Proton working with no extra flags:
put both DLLs in the runner's mods folder as on Windows. Tell us on the
issue tracker if your runner or distribution behaves differently.

## Install once, one way

Close the game and runner. Use the release download from the
[project README](../../README.md), not the source or server archive.

- **Manual:** extract `sixm-mod-p11.zip`. Back up previous copies outside
  the folders the runner scans. Put **both** `sixm.dll` and `sixm_host.dll`
  directly in its mods folder (typically `bin/mods`). No extra subfolder,
  no separate browser DLL. Keep only one active host: check for an older
  copy in the runner's top-level `mods` too. Start Larp with mods enabled.
- **Optional Windows launcher:** extract `SixM-Windows-Launcher.zip`.
  Keep `launcher.bat` with `sixm-launcher.exe`. Run the batch file and
  leave its window open. It finds your runner by itself (LarpCity, VODKA,
  larp-amd, MiniXS, Darner, ReVIctory, OceanDrive and more, also the ones
  AmericasLauncher or the VODKA launcher set up) and puts both DLLs in the
  folder that runner reads. After that you can play from your usual
  launcher; run `launcher.bat --install-only` again to update. CNF Larp and
  Gimzzy can't load mods. See the [launcher guide](../../apps/sixm-launcher/README.txt).

## Get in

1. Once in game, press **F8** if the server browser hasn't opened.
   **F9** is the FasterMP console. New launcher profiles on Neo use **Home**
   for the browser and **F8** for the console. Existing bindings can differ.
   To confirm FasterMP is running, open its console and enter `update`. You
   should get a build number and status. Close the console.
2. If asked, choose a character name. Use 3–16 English letters or digits;
   single spaces, underscores and hyphens are fine inside. Start and end
   with a letter or digit. Avoid default names. Confirm with Enter or A.
   Read the rules. Servers can reserve names.
3. Pick the same server **and mode** as your friends. Choose **Join**
   or select a row and press Enter. If asked to switch modes, finish or
   save anything important before confirming: switching reloads your last
   save. Follow the prompt; restart if FasterMP says it couldn't switch.
4. Wait for the connection message. Press **T**, type `/players` and
   press Enter. No chat? Try `players` in the FasterMP console. The two lists
   can differ: the console shows the players your client can see.

**The browser.** F8 opens on the server you played last, under
**Continue**, with your recent servers beside it. Below are all servers
with their ping (green is close, red is far) and the news. The tabs at
the top (**LB** and **RB** on a pad) switch to **Favourites** (star a
server to keep it there), **History**, **Direct connect**, **Settings**
and the **Guide**. A server that requires Fluxer says so, and its button
reads **Join with Fluxer**. **Switch to Classic view**, at the bottom of
Settings › General, opens the browser from before. It stays your choice
until you pick **New browser** in it.

**Got an invite instead?** In the FasterMP console enter `connect` followed by
a space and the code. For a private address, ask the host for both address
and certificate fingerprint. In **Direct connect**, enter a host and port
(format: `example.com:30120`) and that fingerprint. Or use `join` followed
by the address and fingerprint, separated by a space. An address alone
doesn't verify the server. Only join servers you trust. Read
[what you share](privacy.md) before you join.

**Server on another PC in your home?** Its internet address alone no
longer finds it there, because anyone on your network could answer in its
place. Pick it in the list, use its invite code, give its fingerprint with
the address, or use its address in your home network instead.

## Joining from a launcher

A launcher can ask FasterMP to choose one public listing on the next start.
Only do this after the player selects Join. In FasterMP's mod data folder,
write `launch-join.txt` atomically before starting the game. Set
`SIXM_LAUNCH_JOIN=1` for that game process only. Leave it unset for normal
starts. Older builds ignore the request.

Write one short line (at most 512 bytes) with three space-separated fields:
`<join address with port> <64 hex fingerprint> <free|story|any>`.
Copy the address and certificate fingerprint from the same directory entry.
Use `free` for a name ending in ` (free roam)`, `story` for ` (story mode)`,
and `any` only for an entry without either suffix. Suffixes ignore ASCII case. It is not a wildcard.

FasterMP consumes the file at load. A reload into an existing connection takes
priority. A missing, invalid or expired request (over 15 minutes old)
doesn't fall back to another remembered server on initial load. After a valid
request is consumed, later reloads in the same process without a new request
honor the usual autojoin setting. A new player confirms a name in FasterMP before
joining the selected row. The normal startup browser
must be enabled. It checks a fresh list for exactly one match and uses the
usual Join action. The game may still ask for a mode switch, name or sign-in.
No request grants permission to share a profile. No saved mode or autojoin
preference is changed by the request.


## Connected but alone?

With the supplied chat resource, **free roam** normally uses zone 0.
**Story mode** uses zone 1. You won't see each other across zones, even
on one server. During a story cutscene you can also be alone temporarily.
Check `/players` in chat and `story` in the console. Use `story off` for free
roam or `story on` for story, then check the connection again. Changing
zones is not a way to change game mode.

FasterMP normally tries the last server again at startup. `autojoin off`
disables that; `disconnect` leaves and forgets the server. Both are
console commands.

## Stay up to date

The `p11` on the ZIP means network protocol 11. Both ends must agree.
The **build** is a separate number; a host can warn about or refuse an
older build even on the same protocol.

FasterMP checks for a newer signed client at load and periodically. Automatic
installation waits while connected. Leave the server, then use `update` to
read the status. `update check` requests a check; `update now` explicitly
asks to apply a verified update, even during play. Allow the runner to
reload, restart if needed, then confirm the new build with `update`.
The in-game updater replaces the client, not the host. For a manual
refresh, close the game and replace both files from the new player ZIP.

**No menu, a join error, or unexpected behaviour after joining?**
Start with [troubleshooting](troubleshooting.md). Otherwise see
[how to play](playing.md) and the [command list](commands.md).
