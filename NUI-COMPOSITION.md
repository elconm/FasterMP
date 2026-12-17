# Same-window FasterMP NUI test branch

The opt-in F8 backend binds a WebView2 composition visual to the existing
same-process game HWND. It does not change LARP or draw into the game's
backbuffer; game-only capture can omit it. The existing helper still owns
every non-system NUI resource and is also the startup fallback for F8.

Only the built-in directory's bundled assets are served. The composition DLL
owns its own STA and callbacks and stays loaded for the process lifetime.
FasterMP transfers bounded JSON over a small versioned C ABI and cancels the
session on unload; the worker detaches its visual from the game window.
The app only forwards foreground game-window pointer input while the directory
is visible and relies on existing FasterMP gameplay input capture.

## Isolated checks

On Windows with WebView2 installed:

1. Build the normal helper and the composition DLL:
   ```powershell
   cargo build --locked --offline -p sixm-nui-host
   ```
2. Set SIXM_COMPOSITION_DLL to the absolute path to sixm_nui_composition.dll.
3. Run the three local examples (no real game or window focus required):
   ```powershell
   cargo run --locked --offline -p sixm-nui-host --example composition_smoke
   cargo run --locked --offline -p sixm-nui-host --example composition_abi_smoke -- PATH_TO_COMPOSITION_DLL
   $env:SIXM_SINGLE_WINDOW_NUI='1'
   cargo run --locked --offline -p sixm --example single_window_probe -- PATH_TO_HELPER_EXE
   $env:SIXM_SINGLE_WINDOW_NUI='0'
   cargo run --locked --offline -p sixm --example single_window_probe -- PATH_TO_HELPER_EXE
   ```

The hidden tests cover real page assets, click callback, session shutdown
and transport routing. They do not establish in-game keyboard focus, click
suppression in the title, or behavior under alt-tab/fullscreen. The first
test pass in-game should use no server join: open F8, type into Search,
click a server row (do not join), resize/alt-tab, close with Esc, and verify
the game reacts only after the menu closes. In F9, nui status should report
F8 browser: single-window composition. Scroll wheel is not wired in
the experimental pointer route; use the keyboard to move through the list.

The release stays unchanged and the feature is off unless the DLL was
embedded and SIXM_SINGLE_WINDOW_NUI=1 was set for the game process.
