# FasterMP: notes for Claude Code

@AGENTS.md

The guide above is the whole of it. In short:

- Branch and pull request only. Never push to `main`.
- Before you say it works: `cargo fmt`, then
  `cargo test --no-fail-fast -p larp-net -p sixm-script -p sixm-server -p sixm`, and
  `python tools/check_docs.py`. Report the real summary lines.
- Gameplay changes also need a check in the game, from both players' sides. Say what you couldn't check.
- Network changes keep old and new builds working together, negotiated per connection
  (`crates/larp-net/src/world.rs`).
- No Rockstar or Xbox Live connections, no game files or keys, no personal data or home paths, anywhere.
