# Testing a pull request

A test build is FasterMP made from one pull request before it is merged, so you can try a change and
say whether it works. It is not a release: expect rough edges.

## Get one

Test builds are announced in Fluxer's test-builds channel, and the pull request gets a comment with the
download. The link needs no GitHub account: `FasterMP-test-pr<number>.zip` from the pre-release
`test-pr-<number>` on the [releases page](https://github.com/traidy2222/FasterMP/releases).

A pull request has a test build only after a maintainer puts the `test-build` label on it. While the
label is on, the same link always gives the newest one. `build.txt` in the zip says which commit you
have.

## Install it

1. Close the game.
2. Extract the whole zip to a folder of its own.
3. Run `test-install.bat`. It finds your mods folder, or asks you for it (you can also drop the mods
   folder on the `.bat`). It keeps your release's `sixm.dll` and `sixm_host.dll` beside them as
   `*.release-backup` and copies the test build's in.
4. Start the game as usual. The bottom left of the screen says **TEST BUILD PR #… · commit**, and F8's
   settings say it next to the build number.

A test build never updates itself, so a new release doesn't replace it while you test. That also means
it can't change to the build a server asks for.

## Which servers it can join

Most servers let in only their own build, and refuse a test build: it says it is a test build that can't change build. Play on a
server that takes any build. To host one, use `sixm-server.exe` from the zip (or your own) with these
two lines at the top of `server.toml`, before any `[section]`:

```toml
same_build = false
min_build = 0
```

See [Which clients can join?](../hosting/updates.md#which-clients-can-join) for what they do.

## Report what you found

Comment on the pull request (linked in `build.txt`) or post in the test-builds channel: what you did,
what happened and what you expected. Crash reports from a test build carry its pull request and commit,
so say that you were on one. Leave out your Windows user name, folder paths, IP addresses and keys.

## Go back to the release

Close the game and run `test-install.bat undo`. It puts your release's files back, and the game updates
itself to the newest release at its next start. If the backups are gone, reinstall with the launcher or
download `sixm-mod-p11.zip` from the latest release.
