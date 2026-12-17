# Nine small resources

Each example stands alone. Use one new folder per example in the server's resources directory. Copy the TOML into `resource.toml` and each block below it into the named file. In a test server console use `refresh` then `start <folder>`; after edits use `restart <folder>`. Type slash commands in chat. See the [reference](reference.md) for limits.

## 1. Count players with a command

`/howmany` counts the server, not just nearby players.

```toml
server_scripts = ["server.luau"]
```

`server.luau`

```lua
register_command("howmany", function(id)
    local line = "Connected: " .. #players()
    if id == 0 then print(line) else notice(id, line) end
end, {help="Count connected players"})
```

## 2. A two-choice menu

`/pickcolour` opens a panel. Use up/down, confirm or back. The choice is local and temporary.

```toml
client_scripts = ["client.luau"]
```

`client.luau`

```lua
local open, choice = false, 1
local labels = {"Blue", "Green"}
local function close()
    open = false
    input.capture(false)
    ui.hide("left")
end
local function draw()
    local rows = {{band="title", spans={{0,"Choose a colour"}}}}
    for i, label in ipairs(labels) do
        table.insert(rows, {
            band = if choice == i then "selected" else "plain",
            spans = {{0,label}}
        })
    end
    if not ui.show("left", 24, rows) then close() end
end
register_command("pickcolour", function()
    if open then close() return end
    open = true
    input.capture(true)
    draw()
end)
on("tick", function()
    if not open then return end
    if input.action_pressed("back") then close()
    elseif input.action_pressed("accept") then
        ui.notify("Selected: " .. labels[choice])
        close()
    elseif input.action_pressed("up") or input.action_pressed("down") then
        choice = 3 - choice
        draw()
    end
end)
on("resource_stopping", close)
```

## 3. Nearby player blips

FasterMP exposes a group toggle, not a coordinate marker or a single arbitrary blip. Only the exact folder `playerblips` gets this binding. Use the [included resource](../../apps/sixm-server/resources/playerblips) for normal play; this alternative is for a separate test resources directory **instead of** that folder. Type `/markers` twice with another player nearby.

```toml
client_scripts = ["client.luau"]
```

`client.luau`

```lua
local enabled = false
register_command("markers", function()
    if not playerblips or not playerblips.enable
        or not playerblips.enable(not enabled) then
        ui.notify("Player markers unavailable")
        return
    end
    enabled = not enabled
    ui.notify(if enabled then "Markers on" else "Markers off")
end)
on("resource_stopping", function()
    if enabled then playerblips.enable(false) end
end)
```

## 4. Save a preference

`/compact` toggles a saved preference. Restart the resource and repeat: the next result should be the opposite. This does not change the game's own settings.

```toml
server_scripts = ["server.luau"]
```

`server.luau`

```lua
register_command("compact", function(id)
    local p = player(id)
    if not p then return end
    local key = "compact:" .. p.key
    local value = not store.get(key)
    local ok = pcall(store.set, key, value)
    if not ok then notice(id, "Could not save") return end
    notice(id, if value then "Compact saved" else "Full saved")
end)
```

## 5. One car per player

`/loaner` replaces only this resource's previous car. Ten seconds between attempts. The model comes from the [car list](../../apps/sixm-server/resources/car/server.luau). If the replacement fails the old car is already gone.

```toml
server_scripts = ["server.luau"]
```

`server.luau`

```lua
local cars, nextTry = {}, {}
local function clear(id)
    if cars[id] then remove_object(cars[id]) end
    cars[id] = nil
end
register_command("loaner", function(id)
    local p = player(id)
    if not p or not p.pos then return end
    if now() < (nextTry[id] or 0) then
        notice(id, "Please wait before replacing your car")
        return
    end
    nextTry[id] = now() + 10
    clear(id)
    cars[id] = spawn_car(id, "3d45e1e69ec09232")
    if not cars[id] then notice(id, "No car available") end
end)
on("player_left", function(p)
    clear(p.id)
    nextTry[p.id] = nil
end)
on("resource_stopping", function()
    for _, obj in pairs(cars) do remove_object(obj) end
end)
```

## 6. Welcome on join

Join after starting this resource. Only the new arrival gets the notice. Existing players don't get another greeting on resource restart.

```toml
server_scripts = ["server.luau"]
```

`server.luau`

```lua
on("player_joined", function(p)
    notice(p.id, "Welcome! Open chat to say hello.")
end)
```

## 7. A page with two buttons

On a [browser-enabled client](../../NUI.md) use `/buttons`. Count changes a local number. Close or Escape releases input. If the browser stops responding, use Ctrl+Shift+F8.

```toml
client_scripts = ["client.luau"]
ui_page = "index.html"
files = ["main.js"]
```

`client.luau`

```lua
local n = 0
register_command("buttons", function()
    if not IsNuiReady() then ui.notify("Page not ready") return end
    if not SetNuiFocus(true, true) then return end
    if not SendNUIMessage({open=true}) then SetNuiFocus(false, false) end
end)
RegisterNUICallback("count", function(_, reply)
    n += 1
    reply({count=n})
end)
RegisterNUICallback("close", function(_, reply)
    SetNuiFocus(false, false)
    reply({ok=true})
end)
```

`index.html`

```html
<!doctype html>
<meta charset="utf-8">
<title>Counter</title>
<main hidden>
  <button id="count">Count</button>
  <button id="close">Close</button>
</main>
<script src="main.js"></script>
```

`main.js`

```js
const panel = document.querySelector("main");
const count = document.querySelector("#count");
async function post(name) {
  const r = await fetch("/" + name, {
    method: "POST", headers: {"Content-Type":"application/json"}, body: "{}"
  });
  if (!r.ok) throw Error("No reply");
  return r.json();
}
window.addEventListener("message", e => {
  if (e.data?.open) panel.hidden = false;
});
count.onclick = async () => {
  try { count.textContent = "Count: " + (await post("count")).count; }
  catch { count.textContent = "Try again"; }
};
async function dismiss() {
  try { if ((await post("close")).ok) panel.hidden = true; }
  catch { count.textContent = "Use Ctrl+Shift+F8"; }
}
document.querySelector("#close").onclick = dismiss;
window.addEventListener("keydown", e => {
  if (!panel.hidden && e.key === "Escape") dismiss();
});
```

## 8. Admin-only announcement

A non-admin typing `/breaksoon` should be refused. An admin or the server console (`breaksoon` without slash) sends one fixed line to everyone. Only the server enforces the restriction.

```toml
server_scripts = ["server.luau"]
```

`server.luau`

```lua
register_command("breaksoon", function()
    for _, p in ipairs(players()) do
        notice(p.id, "Short break in five minutes.")
    end
end, {restricted=true, help="Announce a break"})
```
## 9. Keep a car's looks
`/loaner` from recipe 5, but the new car gets the looks of the one it replaces. The looks are the game's own hashes, read back from the old car with `car_looks`, so none are made up. Both cars must be the same model, as another model does not take every part.
```toml
server_scripts = ["server.luau"]
```
`server.luau`
```lua
local cars, nextTry = {}, {}
register_command("loaner", function(id)
    local p = player(id)
    if not p or not p.pos or now() < (nextTry[id] or 0) then return end
    nextTry[id] = now() + 10
    local kept = cars[id] and car_looks(cars[id])
    if cars[id] then remove_object(cars[id]) end
    cars[id] = spawn_car(id, "3d45e1e69ec09232")
    if cars[id] and kept then
        local ok, why = set_car_looks(cars[id], kept)
        if not ok then notice(id, "Your looks were not kept: " .. why) end
    end
end)
```
## 10. Inspect the car you are driving
In a private test resource, use /servicehood while driving your own parked,
unlocked test car. The command checks what the game can read and opens or
shuts the hood. The API will refuse resources that cannot write this car's
state. A real service job must check the server's locks and permission
rules before it asks; this example does not provide a public service job.
~~~toml
client_scripts = ["client.luau"]
~~~
`client.luau`
~~~lua
register_command("servicehood", function()
    local doors = car.doors()
    if doors == nil then
        ui.notify("No readable car")
        return
    local open = false
    for _, door in ipairs(doors) do
        if door == "hood" then open = true end
    local ok, why = car.door("hood", not open)
    if not ok then ui.notify("Hood not changed: " .. (why or "unavailable")) end
~~~
