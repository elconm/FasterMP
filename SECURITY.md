# Security and crash reports

## Reporting a problem

- **A crash or bug:** open an issue with the bug report form. Crash reports the mod sends are already
  stripped to fixed words and numbers (no names, places, files or log text), see the README.
- **A security problem** (a way to run code on another player's PC, take over a server, read someone's
  files or traffic, or forge an update): please **don't post it in a public issue**. Use GitHub's
  "Report a vulnerability" button under the Security tab of this repository so only the maintainer sees it.
  If that button is not there, open an issue that says only "security report, please contact me" and
  nothing else, and wait for a reply.

## What a server can do on your PC

A server sends its scripts and pages to your game, and nobody checks them beforehand. So FasterMP gives them only this.
No software is free of mistakes: if you find a way around it, please report it as described above.

| | A server's scripts and pages |
|---|---|
| Programs, DLLs | No. FasterMP gives scripts and pages nothing that starts or loads one |
| Your files | No. They read only the files that came with them, and FiveM resources their own small notes, kept apart for each server |
| The internet | Scripts talk only to that server. For pages, the built-in browser is set to block network requests; their own files and scripts are answered inside FasterMP |
| Camera, microphone, clipboard, location | No for pages. Voice chat is FasterMP's own and has its own switch |
| FasterMP's updates | No. Those come only from us, signed |
| The F9 console | No. A script can use slash commands, as you can in chat, and open FasterMP's settings |
| Your disk space | FasterMP keeps about 512 MB of servers' files and then removes the oldest. A FiveM resource's notes can take 1 MB more for each resource name |
| Your game | Yes: what the server shows, where you are, what you drive, while you are on it |

A server sees your IP address, as with any online game. **Files you download yourself are something else**:
nothing protects you from a program, a mod DLL or a changed FasterMP that someone tells you to install. A server
never needs one.

## Before you post logs or crash files

Logs and crash dumps can contain your user name, folder paths, IP addresses and account names. Replace
them with `...` before pasting. Never post a server's invite code, a signing key (`*.key`), a token or a
password. If you do, treat it as leaked and replace it.

## Updates

Updates are signed. The mod installs a new `sixm.dll` only if it carries the release key's signature.
Hosts and launchers that pin their own files can turn automatic updates off: see `docs/UPDATES.md`.

## Supported versions

Only the latest release is supported. Players' mods update themselves; a server host updates by
downloading the newest `sixm-server` zip.
