# Where a frame comes from

[Build and run](building.md) · [Code map](code-map.md) · [Network](network.md) · [Release checks](releasing.md)

The server does not draw a second copy of the game. It keeps the world settings, membership and shared object records. Each game simulates its own player and creates local stand-ins ("puppets") for remote players. A headless bot can replace one sender, not the renderer.

```mermaid
flowchart LR
  subgraph A[Sending game]
    I[Input and local simulation] --> T[Mod tick]
    T --> C[Network client]
  end
  C -->|QUIC| S[Server hub]
  R[Server resources] <--> S
  S -->|QUIC| V
  subgraph B[Receiving game]
    V[Client view and history] --> P[Puppet tick]
    P --> G[Local game rendering]
  end
```

## Process boundaries

- **Startup:** [sixm-launcher](../../apps/sixm-launcher/src/main.rs) handles installation and verification. In the game, [sixm-host](../../mods/sixm-host/src/lib.rs) bridges script updates to mod DLLs; its mod entry point recognises an existing API host when the supplied version is at least 4 and the structure is at least as large as the current API. This is not a guarantee of compatibility with every runner. `larp-mod-api` defines the interface. `larp-freemode` handles free roam; `sixm` is the multiplayer client.
- **Presentation:** `sixm-egui` paints into game frames. `sixm-nui-host` keeps browser composition callbacks in a process-lifetime DLL. These are different UI paths. `solo-gpu` and `solo-hle` supply standalone panel and input support.
- **Support crates:** `larp-core` sets output policy, `larp-pe` reads image formats, `larp-loader` loads native images, `larp-game` holds title-specific definitions and `larp-tracy` provides profiling. Workspace membership does not imply every binary links every crate.
- **Shared libraries:** `larp-net` supplies both ends of the connection. `sixm-script` runs resource code in the relevant process: server scripts in `sixm-server`, client scripts in the mod. The separate Node app `sixm-list` handles discovery, not movement relay.

## Trace one movement

1. In [the tick callback](../../mods/sixm/src/lib.rs), a mode switch can end the tick early. On a normal pass, car input, driving and spawn work precede `net::tick`. Resource, console and voice ticks follow it.
2. [net.rs](../../mods/sixm/src/net.rs) samples player state for transmission, subject to a 50 ms send interval on average. A rising take-off can send early. Teleport staging can substitute a public state. Do not equate render rate with send rate.
3. [Client](../../crates/larp-net/src/client.rs) uses a two-worker Tokio runtime, a command channel, an event channel and a mutex-protected `View`. The game does not wait for a peer's next frame. Voice device I/O also runs off the game thread.
4. [The server](../../apps/sixm-server/src/main.rs) runs Tokio, reads blocking console input on a separate thread and uses a select loop for events and timers. The [network hub](../../crates/larp-net/src/server.rs) selects recipients by zone and relevance.
5. On receipt, the client keeps recent samples (up to 20 per player). The next game-side network tick passes a view to [puppets.rs](../../mods/sixm/src/puppets.rs). [walk.rs](../../mods/sixm/src/walk.rs) smooths on-foot motion and [pose.rs](../../mods/sixm/src/pose.rs) applies remote poses. A copy in a vehicle is driven at its owner's real-time speed in this game's units (`pace_of`, `local_pace` in puppets.rs): a game running below real time moves less far per second than its velocity says, on either side. The receiving game draws its local entities.

If a bot is listed but invisible, check the zone and whether it is actually sending states before debugging puppet creation.
