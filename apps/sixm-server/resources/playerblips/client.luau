--!strict
-- The client host owns the markers and removes them when this resource stops.
local supported = type(playerblips) == "table" and type(playerblips.enable) == "function"
local enabled = false

local function set_enabled(value: boolean): boolean
    if not supported or not playerblips.enable(value) then
        return false
    end
    enabled = value
    return true
end

-- Older clients keep playing normally without radar markers.
if supported then
    set_enabled(true)
end

register_command("blips", function(_, args: {string})
    if not supported then
        ui.notify("Player blips need a newer FasterMP client. Update FasterMP and rejoin.", 4500)
        return
    end
    local mode = string.lower(args[1] or "")
    if #args > 1 or (mode ~= "" and mode ~= "on" and mode ~= "off" and mode ~= "status") then
        ui.notify("Use /blips, /blips on, /blips off, or /blips status.", 4500)
        return
    end
    if mode ~= "status" and not set_enabled(mode == "on" or (mode == "" and not enabled)) then
        ui.notify("Player blips are unavailable on this client.", 4500)
        return
    end
    ui.notify(if enabled then "Player blips are on." else "Player blips are off.", 2500)
end, {help="toggles nearby player radar markers: /blips [on|off|status]", usage="/blips [on | off | status]",
    details={"nothing: turns them on or off", "on, off: turns them on or off", "status: says which"}, complete={{"on", "off", "status"}}})
