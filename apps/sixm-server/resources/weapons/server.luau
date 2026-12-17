-- Host choice: admins, everyone or nobody. Unknown values deny all.
local access = "admins"
local names, ids, used, opened = {}, {}, {}, {}
local kinds = {"rifles", "pistols", "melee", "thrown", "tools"}
local verified = {
    rifles = {"13a8dc79"},
    pistols = {"362c337e"},
    melee = {"29e48687", "0208ac5f", "027df103", "ed6e6008", "6b992eee", "d39bacd9"},
    thrown = {"517ab3f0", "25eae03c", "c24e18bf", "82ace2d4"},
    tools = {"eba4bbde", "9b1c613c", "ccca787d"},
}
local groups, available = {}, {}
local kind = "pistols" -- legacy single-item list
for line in weapon_list:gmatch("[^\r\n]+") do
    if line:sub(1, 1) == "#" then continue end
    local header = line:match("^%[([a-z]+)%]%s*$")
    if header then
        assert(verified[header], "Unknown equipment kind")
        kind = header
        continue
    end
    local name, key = line:match("^([a-z0-9_-]+)%s+(%x+)%s*$")
    assert(name and #name <= 40 and table.find(verified[kind], key)
        and not verified[name] and not ids[name] and #names < 99, "Invalid equipment entry")
    table.insert(names, name)
    ids[name] = key
    groups[kind] = groups[kind] or {}
    table.insert(groups[kind], name)
end
assert(#names > 0, "Empty equipment list")
for _, group in kinds do
    if groups[group] then table.insert(available, group) end
end
table.sort(names)

local function allowed(id)
    return access == "everyone" or (access == "admins" and is_admin(id))
end

local function say(id, text)
    net.emit(id, "chat:add", {kind="system", text=text})
end

local function request(id, query)
    if type(id) ~= "number" or id <= 0 or id > 4294967295 or id % 1 ~= 0 then return end
    local p = player(id)
    if not p then return end
    local t = now()
    if used[id] and t - used[id] < 3 then return end
    used[id] = t
    if not allowed(id) then return say(id, "Equipment is restricted here.") end
    if not p.pos then return say(id, "Wait until you have joined.") end
    if type(query) ~= "string" or #query > 40 then return say(id, "Use /weapon and a short name.") end
    query = query:lower()
    if query == "" then return say(id, "Choose /weapon kind: " .. table.concat(available, ", ")) end
    if groups[query] then
        return say(id, "Choose /weapon name: " .. table.concat(groups[query], ", ", 1, math.min(6, #groups[query])))
    end
    local key = ids[query]
    if not key then
        local matches = {}
        for _, name in names do
            if name:find(query, 1, true) then table.insert(matches, name) end
        end
        if #matches == 0 then return say(id, "No match. /weapon lists kinds.") end
        if #matches > 1 then
            local prefix = "Several matches: "
            return say(id, prefix .. table.concat(matches, ", ", 1, math.min(5, #matches))
                .. (if #matches > 5 then " (narrow the search)" else ""))
        end
        key = ids[matches[1]]
    end
    net.emit(id, "weapons:apply", key)
end

register_command("weapon", function(id, args)
    request(id, if #args > 1 then false else args[1] or "")
end, {help="List or choose equipment: /weapon [name]", usage="/weapon [kind or name]",
    details={"nothing: the kinds", "kind: what it has, e.g. /weapon pistols", "name: part of a name to take it", "the server may keep it for admins"},
    complete = {table.move(names, 1, #names, #kinds + 1, table.clone(kinds))}})
-- Local server events only. Clients cannot supply a target.
on("weapons:script", function(id, name) request(id, name) end)
net.on("weapons:list", function(id, ...)
    if select("#", ...) ~= 0 or not id or id <= 0 or not player(id) then return end
    local t = now()
    if opened[id] and t - opened[id] < 1 then return end
    opened[id] = t
    net.emit(id, "weapons:page", if allowed(id) then groups else {}, access == "admins")
end)
net.on("weapons:pick", function(id, key, ...)
    if select("#", ...) ~= 0 or type(key) ~= "string" or #key > 40 then return end
    if ids[key] then request(id, key) end
end)

-- Taking a weapon back, for server scripts: take_weapon(id, hash). It is not
-- limited by `access`, which is about who may be given equipment. Clients
-- cannot start it; the player's game is asked and what it answers is a claim.
local answer_ms = 5000
local reasons = {}
for _, why in {"bare hands", "not carried", "not in free roam", "no player", "dead", "in car",
    "the game would not take it", "update FasterMP"} do
    reasons[why] = true
end
local taking = {} -- player id -> the take still waiting for their game

local function taken(id, hash, ok, why)
    emit("weapons:taken", id, hash, ok, why)
end

on("weapons:take", function(id, hash)
    if type(id) ~= "number" or type(hash) ~= "string" then return end
    hash = hash:lower()
    if #hash > 8 or not hash:match("^%x+$") or tonumber(hash, 16) == 0 then
        return taken(id, hash:sub(1, 8), false, "not a weapon")
    end
    if not player(id) then return taken(id, hash, false, "no such player") end
    if taking[id] then return taken(id, hash, false, "busy") end
    local entry = {hash = hash}
    taking[id] = entry
    -- A game that never answers (an old FasterMP, a lost message) is not waited for.
    set_timeout(answer_ms, function()
        if taking[id] == entry then
            taking[id] = nil
            taken(id, hash, false, "no answer")
        end
    end)
    net.emit(id, "weapons:remove", hash)
end)
net.on("weapons:removed", function(id, hash, ok, why, ...)
    local entry = id and taking[id]
    if select("#", ...) ~= 0 or not entry or hash ~= entry.hash or type(ok) ~= "boolean" then return end
    taking[id] = nil
    if ok then return taken(id, hash, true, nil) end
    taken(id, hash, false, if reasons[why] then why else "refused")
end)

on("player_left", function(p)
    opened[p.id], used[p.id] = nil, nil
    local entry = taking[p.id]
    taking[p.id] = nil
    if entry then taken(p.id, entry.hash, false, "left") end
end)
