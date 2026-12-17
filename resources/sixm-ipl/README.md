# FasterMP IPL configuration

Copy this resource into your server's resources/sixm-ipl folder and use an
updated FasterMP client in Free Roam with empty_world enabled. The server sends
the same config to each player, including late joiners.

Every entry in config.luau defaults to `remove = true`. Set `remove = false`
to let the game manage that IPL. The San 4 San studio boards are entry 12.
Other entries are candidates and may affect unrelated map placements.
Restart the resource to apply config edits. The client applies configured
removals on join and checks every five seconds for IPLs becoming active again.
On resource stop it requests placements that the resource removed while active.

Use `iplnear` in F9 to find IPL hashes with cached map bounds within 100 metres.
Pass a radius such as `iplnear 50` to narrow the scan. Results can include
inactive IPLs and IDs outside this config. Distance is to approximate map
chunk bounds. A result at 0m covers your current position.

On localhost, use a result number from the latest scan. For example,
`execute ipl remove #1` removes the first result. Numbers change with each
scan and reset on reconnect. A hash works too, as in
`execute ipl remove DCF8F998364AC4B7`.
Use `execute ipl restore` to undo the trial. You can also use a config index
such as `12`. A trial pauses automatic removal for that hash.

For automatic removal, add `{ hash = "DCF8F998364AC4B7", remove = true },`
to the placements table in config.luau and run `restart sixm-ipl` in the
server console. The updated client accepts up to 256 registered
placements that require removal. Run `execute iplprobe` to check the list.
