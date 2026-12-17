local function normalize(value)
    return string.upper(value):gsub("^0X", ""):gsub("_", "")
end

local ids = {}
for index, placement in IPLConfig.placements do
    ids[index] = normalize(placement.hash)
end
local trial = nil
local function log(text)
    print("[ipl] " .. text)
end

local function status(hash, index)
    local active = ipl.active(hash)
    local label = "unknown or unavailable"
    if active ~= nil then label = if active then "active" else "inactive" end
    log((index and tostring(index) .. " " or "") .. hash .. " " .. label)
    return active
end

local function ready()
    if not ipl or not ipl.remove_configured or not ipl.ready() then
        log("Requires the updated FasterMP client in Free Roam on an empty-world server.")
        return false
    end
    return true
end

local function probe()
    if not ready() then return end
    for i = 1, #ids do status(ids[i], i) end
    log("Use iplnear for nearby hashes or execute ipl remove <index or hash>.")
end

local function restore()
    if not trial then return log("No pending trial.") end
    local old = trial
    if not ipl.change(old.hash, old.before) then
        return log("Restore call failed. Retry execute ipl restore.")
    end
    trial = nil
    log("Restore sent for " .. old.hash .. " to active=" .. tostring(old.before))
    set_timeout(2000, function()
        if not trial then status(old.hash, old.index) end
    end)
end

local function command(_, args)
    local action = args[1]
    if action == "restore" then return restore() end
    if not ready() then return end
    if action == "status" and not args[2] then return probe() end
    local key = normalize(args[2] or "")
    local nearby = key:match("^#(%d+)$")
    if nearby then
        local number = tonumber(nearby)
        if not number or number < 1 or number > 65536 then
            return log("Invalid nearby IPL number.")
        end
        if not ipl.nearby_hash then return log("Update FasterMP to use nearby IPL numbers.") end
        local resolved = ipl.nearby_hash(number)
        if not resolved then return log("Run iplnear and choose a number from that scan.") end
        key = resolved
    end
    local isHash = #key == 16 and key:match("^%x+$") and key ~= "0000000000000000"
    local index = if isHash then table.find(ids, key) else tonumber(key)
    local hash = if isHash then key else ids[index or 0]
    if not hash or (action ~= "status" and action ~= "request" and action ~= "remove") then
        return log("execute ipl status|request|remove <nearby #number, config index or hash> / execute ipl restore")
    end
    local before = status(hash, index)
    if action == "status" or before == nil then return end
    if not ipl.can_trial() then return log("Manual trials require a loopback server.") end
    if trial then return log("First run execute ipl restore for " .. trial.hash) end
    local want = action == "request"
    if before == want then return log("Already in that state. No change sent.") end
    if not ipl.change(hash, want) then return log("Native unavailable or call failed.") end
    local current = { hash = hash, index = index, before = before }
    trial = current
    log(action .. " sent. Use execute ipl restore when finished.")
    set_timeout(2000, function()
        if trial == current and status(hash, index) ~= want then
            log("Requested state not observed yet. Recheck after streaming.")
        end
    end)
end

register_command("iplprobe", probe)
register_command("ipl", command)
local function apply_config()
    if not ipl or not ipl.remove_configured or not ipl.ready() then return end
    for index, placement in IPLConfig.placements do
        local hash = ids[index]
        if placement.remove and (not trial or trial.hash ~= hash)
            and ipl.remove_configured(hash) then
            log("Configured removal requested for " .. hash)
        end
    end
end

on("resource_started", function()
    set_timeout(2500, apply_config)
    set_interval(5000, apply_config)
end)
on("resource_stopping", function()
    if trial then restore() end
    if ipl and ipl.restore_configured and ipl.restore_configured() > 0 then
        log("Some configured IPLs could not be restored.")
    end
end)
