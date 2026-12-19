# Test builds of pull requests

Testers can try a pull request without anyone building or uploading it by hand. The tester's side is in
[Testing a pull request](../players/test-builds.md).

## How it works

1. **Every pull request's build is a test build.** The `build` job of the `test` workflow
   (`.github/workflows/test.yml`) sets `SIXM_TEST_BUILD=<number>-<short commit>` before building. The
   build is the pull request merged onto its base, as CI always builds it. `sixm.dll` then:
   - never updates itself, neither to a release nor to the build a server asks for
     (`update::TEST_BUILD`), so a release can't replace it while someone tests;
   - shows **TEST BUILD PR #N · commit** at the bottom left of every frame and in both settings pages;
   - adds `test=<number>-<commit>` to its `ev=crash_place` and `ev=join` lines, so a crash report says
     which test build it came from.

   The job zips `sixm.dll`, `sixm_host.dll`, `sixm-server.exe`, `build.txt` and the files in
   `tools/test-build/` (the tester's `README.txt` and `test-install.bat`) and keeps the zip as the
   artifact `test-build` for 7 days. Nothing is handed to anyone yet.
2. **A maintainer puts the `test-build` label on the pull request.** Only people who can triage the
   repository can label, so nobody hands testers code that no maintainer looked at.
3. **`.github/workflows/test-build.yml` publishes it** (`tools/test_build_publish.py`). It runs after
   every finished `test` run of a pull request, and after `test-build-event.yml`, a small workflow with
   no permissions that only notes the label put on or taken off or the pull request closed. (GitHub
   doesn't run `pull_request_target` on this public repository, so label events reach the publisher
   this way.) A finished run only says which pull request to look at; nothing else in it is believed.
   Then one job per pull request at a time (the workflow's lock) brings its test build in step
   with the pull request **as it is now**, so a late or stale event can't undo a newer one:
   - labelled, open, and a passed build of its head: the pre-release `test-pr-<N>` (never marked
     latest, so no updater, launcher or website takes it) with `FasterMP-test-pr<N>.zip`, a download
     that needs no GitHub sign-in and keeps its link;
   - label off or closed: the pre-release and its tag are deleted;
   - otherwise (the build isn't done, or a fork's newer commit): what is there stays.

   Right before the download goes up, and again once it is up, the pull request is read again; if the
   label came off meanwhile, the download comes down. Only once it is up and the right size do the
   comment on the pull request and the post in Fluxer's test-builds channel (title, **What to test**,
   link; mentions taken out) say so.
4. **New commits.** For a branch in this repository, each new commit whose `test` run passes is
   published while the label stays on. For a pull request from a fork, only a head commit a maintainer
   saw: the pull request's timeline must show the label put on, by someone who can write to the
   repository, after every `test` run of that commit began. A newer commit waits until a maintainer
   takes the label off and puts it on again.

## Safety

`test-build.yml` runs with this repository's token and secrets (`workflow_run`), so it never checks out or runs anything from the pull request. It takes the
script from the default branch, and the build only from a passed `test` run of the pull request's exact
head commit from its own repository. It checks the artifact: exactly the expected entries, once each,
plain files, each within its size unpacked, and a `build.txt` whose `pr=`, `head=` and `base=` lines
are exactly this pull request, commit and base. Testers get a zip the publisher builds itself: the three
programs from the artifact, a fresh `build.txt`, and `test-install.bat` and `README.txt` from the
**default branch** (a pull request's own changes to them aren't handed out). The title and description
are only text: never put them into a shell command.

`test-install.bat` is all or nothing. Install keeps the release once (`*.release-backup`, or
`*.release-none` for a file it didn't have), stages both new files beside the old ones and swaps them
in, putting the release back if the second swap fails. Undo puts both back and only then deletes the
backups, so an undo that fails (the game still open) can simply be run again.

## Setting up

- The `test-build` label (any colour).
- The repository secret `FLUXER_TEST_BUILDS_WEBHOOK`: a webhook of Fluxer's test-builds channel. Without
  it, everything but the Fluxer post works.
- A server that takes any build for testers (`same_build = false`, `min_build = 0`).

## Checking it

`python3 tools/test_test_build_publish.py` tests the decisions (label, fork, closed), the comment and
post text, and the zip check without GitHub.
