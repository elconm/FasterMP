# Player blips

A client-only server resource for radar and map markers. New servers have it. A server made before it was a default one gets it by running `sixm-server init` (a Docker server does that at each start), or by placing this folder under `resources/playerblips`. It uses the FasterMP client's bounded `playerblips.enable(boolean)` capability. No separate server script, native access from Lua, or additional network messages are needed.

Markers default to on when supported. Use `/blips` to toggle them, `/blips on` or `/blips off` to set them explicitly, and `/blips status` to check. This changes only your own display for the current resource session. Older clients can join but won't see markers.
