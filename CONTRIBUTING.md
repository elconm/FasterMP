# Contributing to FasterMP

Thanks for helping. Please read this first: whatever is merged into `main` goes out in the next release,
and the public servers and every player's mod update themselves from releases. So nothing goes straight to
`main`: everyone works on a branch and opens a pull request, and a maintainer merges it.

Working with a coding agent, or want the day-to-day workflow? Read [AGENTS.md](AGENTS.md).

## Build and test

Windows, Rust (the version in `rust-toolchain.toml` installs itself with rustup) and the Visual Studio C++
build tools.

```
cargo build --release -p sixm-server -p sixm -p sixm-host
cargo test --no-fail-fast -p larp-net -p sixm-script -p sixm-server -p sixm
```

To try your build in the game, copy both `sixm.dll` and `sixm_host.dll` from `target/release` into your runner's
mods folder.

The tests need no game. Anything that needs the running game (natives, spawning, replication) cannot be
tested in CI: say in your pull request what you checked in the game and what you did not.

## Making a change

1. Fork, or branch off `main`. One change per branch.
2. Keep it small and in the area you are fixing. `mods/sixm/src/puppets.rs` and `pose.rs` are large and
   busy: tell us before a big edit there so two people don't collide.
3. Add a test where the change can be tested without the game (the network code, the server, the Luau
   scripting layer and the parsers can).
4. Run the tests above and `cargo fmt`. A pull request must pass the test workflow.
5. Open the pull request and fill in the template, including **What to test**. A maintainer merges, and it
   goes out in the next release.

### Test builds

A maintainer can put the `test-build` label on a pull request. Testers then get a download of it (a
pre-release, a comment here and a post in Fluxer's test-builds channel), with your **What to test**
section. The game shows that it is a test build and never updates itself. New commits on a branch in this
repository are published while the label stays on; from a fork, a maintainer labels again for each one.
See [test builds](docs/dev/test-builds.md) and the [tester guide](docs/players/test-builds.md).

### Size of a pull request

Big changes are welcome: they just land as a few smaller pull requests rather than one.

- **One feature or fix per pull request.** A refactor goes in its own pull request, apart from the feature that needs it.
- **Aim for under about 1,500 changed lines.** A new self-contained module (its own file or folder) can be larger.
- **Core network code goes first and small.** Changes to `crates/larp-net` (server, protocol, client),
  combat, puppets and object sync land in their own pull request before the feature built on them.
- **Big work lands as a stack.** Open the first piece against `main`; open the next ones once it is merged,
  or say clearly that they depend on it. Don't point a pull request at another pull request's branch: it
  never reaches `main`.
- **Rebased on current `main`** and green in CI before review.
- **Say how you tested it in the game.** For anything that changes what other players see (sync, combat,
  vehicles, traffic), tell us how many players, for how long, on which runner, and post any crash logs
  (remove your Windows user name, folder paths, IP addresses and keys from them first).
  For large sync changes the maintainers will also run a crowd test and can set up a test slot with players.

If you aren't sure how to split something, open an issue or ask in the Fluxer first: we're happy to help.

## Rules of the project

- **No Rockstar or Xbox Live connections and no ROS bypass.** FasterMP's multiplayer is its own.
- No game files, assets, keys or dumps in the repository. `*.key`, `*.pem`, `*.cert` and `.env*` are ignored
  on purpose: keep them out of commits.
- Natives and findings go in `crates/larp-mod-api/natives/ours.json` with `tested` set only once you have
  called the native in the game. See `docs/modding/native-mods.md`.
- Wire changes (anything in `crates/larp-net` that goes over the network) must keep old clients and servers
  working together, or negotiate by capability. Say how you checked.
- Don't put names, paths under your home folder, IP addresses or accounts in commits, logs or issues.

## Credits

FasterMP builds on other people's work, and that credit must stay.

- **Keep every licence notice and credit line.** Don't remove or shorten the licence beside the natives
  list (`crates/larp-mod-api/natives`, MIT), the jQuery notice in `crates/sixm-nui-host`, the `LICENSE`
  file, or the "What is shared" and licence sections of the README.
- **Anything you bring in from elsewhere** (code, data, an idea you copied closely) needs its source,
  author and licence written down: in the file's header, and in the README's licence section if it ships.
  Only bring in code whose licence is compatible with GPL-3.0-or-later. If you are not sure, ask first.
- **Your own work is credited to you** in the git history, so commit under the name you want shown. A
  `Co-Authored-By:` line is welcome when someone else helped.
- **Forks and mods built on FasterMP** must keep the same: the `LICENSE`, the credits above, and a note that
  they are modified.

## Reporting a bug

Use the bug report form under Issues. It asks for the build, the runner (stock larp or a fork), and the log
lines around the problem: those answer most questions at once.

## Licence

GPL-3.0-or-later. By contributing you agree your change is under it.
