-- One page in F3 with everything on the host's list, kind by kind.
local choices = {}
local pending = false
net.on("weapons:page", function(groups, restricted)
    if type(ui.page) ~= "function" or type(weapon_step) ~= "function" then return end
    choices = {}
    local rows = {}
    for _, kind in {"rifles", "pistols", "melee", "thrown", "tools"} do
        for _, name in (type(groups) == "table" and groups[kind]) or {} do
            local id = "item_" .. name
            local label = name:gsub("[-_]", " ")
            choices[id] = name
            table.insert(rows, {id=id, label=label:sub(1, 1):upper() .. label:sub(2), admin=restricted == true})
        end
    end
    ui.page(if #rows > 0 then {title="Weapons", rows=rows} else nil)
end)
on("menu_select", function(id)
    if choices[id] then net.emit("weapons:pick", choices[id]) end
end)
on("resource_started", function()
    net.emit("weapons:list")
    set_interval(30000, function() net.emit("weapons:list") end)
end)
local function step(key)
    local result = weapon_step(key)
    pending = result == "waiting"
    if not pending then ui.notify(result) end
end
net.on("weapons:apply", function(key)
    if type(weapon_step) ~= "function" then ui.notify("Update FasterMP to use equipment.") return end
    if pending then
        ui.notify("Still waiting for your last choice. Try again when it finishes.")
        return
    end
    if type(key) == "string" and #key == 8 and key:match("^%x+$") then step(key) end
end)
on("tick", function() if pending then step(nil) end end)
-- The server takes a weapon back. weapon.remove only touches this player.
net.on("weapons:remove", function(hash)
    if type(hash) ~= "string" or #hash > 8 or not hash:match("^%x+$") then return end
    local ok, why = false, "update FasterMP"
    if type(weapon) == "table" and type(weapon.remove) == "function" then
        local called, result, reason = pcall(weapon.remove, hash)
        if called then ok, why = result == true, reason else why = "the game would not take it" end
    end
    net.emit("weapons:removed", hash, ok, why or "")
end)
