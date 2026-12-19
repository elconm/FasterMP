FasterMP test build
===================

This is a build of one pull request, made for testing before it is merged.
It is not a release: it can have bugs a release doesn't. Which pull request
and commit it is: build.txt, and the tag at the bottom left of the game.

Install
-------
1. Close the game.
2. Extract this whole zip to a folder of its own.
3. Double-click test-install.bat. It finds your mods folder (or asks for it;
   you can also drop the mods folder on the .bat), keeps your release's
   sixm.dll and sixm_host.dll there as *.release-backup, and copies this
   build's in.
4. Start the game as usual. "TEST BUILD PR #..." shows at the bottom left,
   and in F8's settings next to the build number.

A test build never updates itself, so a new release won't replace it.

Join a server that takes any build
----------------------------------
Most servers let in only their own build. A test build can't change build by
itself, so such a server refuses it. Use a test server,
or host one: sixm-server.exe in this zip, with these in server.toml (before
any [section]):

    same_build = false
    min_build = 0

Go back to the release
----------------------
Close the game and run:   test-install.bat undo
It puts the release's files back; the game updates itself again from there.

Report what you found
---------------------
On the pull request (link in build.txt) or in Fluxer's test-builds channel:
what you did, what happened, what you expected. Crash reports from a test
build carry its pull request and commit, so say that you were on one.
