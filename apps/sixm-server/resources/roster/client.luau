-- The list is this game's own; only the levels come from the server (its
-- server.luau, with the `online` game mode), asked for once when this starts.
local PAGE_SIZE = 64
local open = false
local next_update = 0
local refresh_id = 0
local previous = nil
-- Levels by player ID, as the server last sent them.
local levels = {}
-- Older builds can still use the command without calling an unknown key.
local supports_grave = type(input.has_key) == "function" and input.has_key("grave")

-- Who this player muted, by ID; nil where there is no voice, or the game's
-- FasterMP is too old to say.
local function muted_players()
    if type(voice) ~= "table" or type(voice.mutes) ~= "function" then return nil end
    local ids = voice.mutes()
    if not ids then return nil end
    local muted = {}
    for _, id in ids do muted[id] = true end
    return muted
end

local function close()
    if not open then return end
    open = false
    previous = nil
    SendNUIMessage({type="sixm-roster-close"})
    SetNuiFocus(false, false)
end

local function can_open()
    if type(input.overlay_busy) == "function" and input.overlay_busy() then return false end
    return type(IsNuiReady) == "function" and IsNuiReady() and type(RegisterNUICallback) == "function"
end

local function snapshot()
    local self = me()
    if not self then return nil end
    local members = {}
    local muted = muted_players()
    for _, p in players() do
        table.insert(members, {id=p.id, name=p.name, self=p.id == self.id, muted=muted and muted[p.id], level=levels[p.id]})
    end
    table.sort(members, function(a, b)
        if a.self ~= b.self then return a.self end
        return a.id < b.id
    end)
    local info = if type(roster_session) == "function" then roster_session() else {}
    return {members=members, mode=info.mode, latency=info.latency, server=info.server, voice=muted and true or nil}
end

local function update()
    local data = snapshot()
    if not data then close(); return end
    local keys = {tostring(data.latency), tostring(data.mode), tostring(data.voice), tostring(data.server)}
    for _, p in data.members do
        table.insert(keys, tostring(p.id) .. ":" .. tostring(p.self) .. ":" .. tostring(p.muted) .. ":" .. tostring(p.level) .. ":" .. tostring(p.name))
    end
    local fingerprint = table.concat(keys, "\0")
    if fingerprint == previous then return end
    refresh_id += 1
    local token = refresh_id
    local total = #data.members
    local ok = SendNUIMessage({type="sixm-roster-start", id=token, total=total, mode=data.mode, latency=data.latency, server=data.server, voice=data.voice, closeKey=type(input.action_key)=="function" and input.action_key("roster") or nil})
    if not ok then return end
    for first = 1, total, PAGE_SIZE do
        local batch = {}
        for i = first, math.min(first + PAGE_SIZE - 1, total) do
            local p = data.members[i]
            local stop = utf8.offset(p.name, 41)
            table.insert(batch, {id=p.id, name=if stop then p.name:sub(1, stop - 1) else p.name, self=p.self, muted=p.muted, level=p.level})
        end
        if not SendNUIMessage({type="sixm-roster-part", id=token, first=first, rows=batch}) then return end
    end
    if SendNUIMessage({type="sixm-roster-commit", id=token}) then previous = fingerprint end
end

local function toggle()
    if open then close(); return end
    if not me() then
        ui.notify("Join a FasterMP session to see its players.", 2500)
        return
    end
    if not can_open() then return end
    SetNuiFocusKeepInput(false)
    if SetNuiFocus(true, true) ~= true then return end
    open = true
    next_update = now() + 1
    update()
end

if type(RegisterNUICallback) == "function" then
    RegisterNUICallback("roster-close", function(_, reply)
        reply({ok=true})
        close()
    end)
    RegisterNUICallback("roster-mute", function(data, reply)
        local ok = open and muted_players() ~= nil and type(data) == "table"
            and type(data.id) == "number" and data.id >= 1 and data.id <= 4294967295 and data.id % 1 == 0
            and type(data.muted) == "boolean" and voice.mute(data.id, data.muted)
        reply({ok=ok == true})
        if ok then update() end
    end)
end
local function level(v)
    if type(v) == "number" and v >= 1 and v <= 9999 and v % 1 == 0 then return v end
    return nil
end
-- All of them, asked for as this starts.
net.on("roster:levels", function(list)
    local got = {}
    if type(list) == "table" then
        for _, e in list do
            if type(e) == "table" and type(e.id) == "number" then got[e.id] = level(e.level) end
        end
    end
    levels = got
    if open then update() end
end)
-- Those that changed in a pass, all at once (none: no level now). One
-- redraw for the lot.
net.on("roster:changed", function(list)
    if type(list) ~= "table" then return end
    for _, e in list do
        if type(e) == "table" and type(e.id) == "number" then levels[e.id] = level(e.level) end
    end
    if open then update() end
end)
on("resource_started", function() net.emit("roster:hello") end)
register_command("roster", toggle, {help="shows players and IDs in this session", usage="/roster",
    details={"no values: opens or closes the list of players and their #ids"}})
on("tick", function()
    if open then
        if type(IsNuiFocused) == "function" and not IsNuiFocused() then close(); return end
        if now() >= next_update then
            next_update = now() + 1
            update()
        end
        return
    end
    if type(input.action_pressed) == "function" then
        if input.action_pressed("roster") then toggle() end
    elseif (supports_grave and input.pressed("grave"))
        or (type(input.pad_pressed) == "function" and input.pad_pressed("rb+down")) then
        toggle()
    end
end)
