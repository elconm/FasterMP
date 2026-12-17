-- This resource can open the settings, but cannot read the mic or override
-- the player's persistent preferences. Recorder and push-to-talk are native.
on("resource_started", function()
    if voice ~= nil and voice.wideband ~= nil then voice.wideband() end
end)
register_command("voice", function()
    if voice ~= nil and voice.settings ~= nil then voice.settings() end
end, {help = "open FasterMP voice settings; your talk key is N unless you change it", usage = "/voice",
    details = {"no values: opens the voice settings; /voicerange sets how far you carry"}})

-- The range map: who is around you and inside your voice range. It only
-- draws; it takes no focus and no input. The server says the range.
local PERIOD = 0.2 -- seconds between two looks around
local MAX_ROWS = 24 -- the nearest ones; the rest would not fit anyway
local REACH = 1.6 -- how far past the range someone still shows, at the edge
local shown = false
local range: {label: string, metres: number}? = nil
local next_look = 0
local next_ask = 0
local previous = nil

local function supported(): boolean
    return type(SendNUIMessage) == "function" and type(IsNuiReady) == "function"
end

local function talking(id: number?): boolean
    return type(voice) == "table" and type(voice.talking) == "function" and voice.talking(id) == true
end

local function key_hint(): string?
    if type(input.action_key) ~= "function" then return nil end
    local k = input.action_key("voicemap")
    if type(k) ~= "string" or k == "" then return nil end
    return k
end

-- Where others are, turned so that up is where this player faces; nil while
-- this player is nowhere yet.
local function snapshot()
    local self = me()
    if not self then return nil end
    local here = player(self.id)
    if not here or not here.pos then return nil end
    local metres = if range then range.metres else nil
    local heading = here.heading
    local turn = math.rad(heading or 0)
    local c, s = math.cos(turn), math.sin(turn)
    local rows = {}
    local reach = (metres or 30) * REACH
    for _, p in players() do
        if p.id ~= self.id then
            local other = player(p.id)
            if other and other.pos then
                local dx, dy = other.pos.x - here.pos.x, other.pos.y - here.pos.y
                -- The dot is drawn flat (x, y), but the range counts height too, as the
                -- server's voice does: someone two floors up is not inside it.
                local dz = (other.pos.z or 0) - (here.pos.z or 0)
                local d = math.sqrt(dx * dx + dy * dy + dz * dz)
                if d <= reach then
                    -- The game's headings turn counter-clockwise from north.
                    table.insert(rows, {
                        id = p.id,
                        name = p.name,
                        x = dx * c + dy * s,
                        y = -dx * s + dy * c,
                        d = d,
                        inside = metres ~= nil and d <= metres,
                        talking = talking(p.id),
                    })
                end
            end
        end
    end
    table.sort(rows, function(a, b) return a.d < b.d end)
    -- Counted before the nearest are kept: on a full server more are
    -- inside than fit on the map.
    local inside = 0
    for _, r in rows do
        if r.inside then inside += 1 end
    end
    while #rows > MAX_ROWS do table.remove(rows) end
    return {
        mode = if range then range.label else nil,
        metres = metres,
        inside = inside,
        turned = heading ~= nil,
        talking = talking(nil),
        key = key_hint(),
        rows = rows,
    }
end

local function hide()
    previous = nil
    if supported() then SendNUIMessage({type = "sixm-voicemap-hide"}) end
end

-- Sends what changed, to the half metre and in whole names. While this
-- player is nowhere (loading, switching), the last picture goes away.
local function draw()
    local data = snapshot()
    if not data then
        if previous ~= nil then hide() end
        return
    end
    -- Rounded first, so the fingerprint sees what would be drawn: a move
    -- that changes no half metre sends nothing.
    for _, r in data.rows do
        local stop = utf8.offset(r.name, 25)
        if stop then r.name = r.name:sub(1, stop - 1) end
        r.x = math.floor(r.x * 2 + 0.5) / 2
        r.y = math.floor(r.y * 2 + 0.5) / 2
        r.d = math.floor(r.d + 0.5)
    end
    local parts = {tostring(data.mode), tostring(data.metres), tostring(data.turned), tostring(data.talking), tostring(data.key), tostring(data.inside)}
    for _, r in data.rows do
        -- Inside and the distance too: a move only up or down changes them,
        -- not x or y.
        table.insert(parts, string.format("%d:%s:%g:%g:%d:%s:%s", r.id, r.name, r.x, r.y, r.d, tostring(r.inside), tostring(r.talking)))
    end
    local fingerprint = table.concat(parts, "\0")
    if fingerprint == previous then return end
    if SendNUIMessage({type = "sixm-voicemap", map = data}) then previous = fingerprint end
end

local function set_shown(on: boolean): boolean
    if on and not (supported() and IsNuiReady()) then return false end
    shown = on
    if on then
        next_look = 0
        next_ask = 0
    else
        hide()
    end
    return true
end

net.on("voice:range", function(label, metres)
    if type(label) ~= "string" or type(metres) ~= "number" then return end
    range = {label = label, metres = metres}
end)

register_command("voicemap", function(_, args: {string})
    local mode = string.lower(args[1] or "")
    if #args > 1 or (mode ~= "" and mode ~= "on" and mode ~= "off" and mode ~= "status") then
        ui.notify("Use /voicemap, /voicemap on, /voicemap off, or /voicemap status.", 4500)
        return
    end
    if mode ~= "status" and not set_shown(mode == "on" or (mode == "" and not shown)) then
        ui.notify("The voice range map needs FasterMP's browser UI (F9: nui status).", 4500)
        return
    end
    local key = key_hint()
    ui.notify(if shown
        then "Voice range map is on." .. (if key then " " .. key .. " hides it." else "")
        else "Voice range map is off.", 2500)
end, {help = "shows who is around you and inside your voice range: /voicemap [on|off|status]", usage = "/voicemap [on | off | status]",
    details = {"no values: shows or hides the map", "on, off: shows or hides it", "status: says whether it is shown"},
    complete = {{"on", "off", "status"}}})

on("tick", function()
    if type(input.action_pressed) == "function" and input.action_pressed("voicemap")
        and not set_shown(not shown) then
        ui.notify("The voice range map needs FasterMP's browser UI (F9: nui status).", 4500)
    end
    if not shown then return end
    -- Not over the game's own map and menus.
    if type(IsTitleOverlayOpen) == "function" and IsTitleOverlayOpen() then
        if previous ~= nil then hide() end
        return
    end
    local t = now()
    if range == nil and t >= next_ask and me() then
        next_ask = t + 5
        net.emit("voice:ask")
    end
    if t >= next_look then
        next_look = t + PERIOD
        draw()
    end
end)

on("resource_stopping", function()
    if shown then hide() end
end)
