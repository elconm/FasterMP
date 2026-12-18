-- What a FiveM resource's scripts expect to find, made from sixm's own
-- functions. Runs once in the resource's globals, before its scripts.
-- Written for sixm from FiveM's public documentation; none of it is FiveM's code.
local host = __fivem
__fivem = nil

local SIDE_SERVER = SERVER == true
local sixm_on, sixm_net, sixm_register = on, net, register_command
local set_timeout, clear_timer, sixm_print = set_timeout, clear_timer, print
local sixm_json, sixm_now, me_name = json, now, resource
local sixm_provide = provide
local sixm_execute, sixm_input, sixm_ui, sixm_files = execute, input, ui, files
local raw_type = type
local create, resume, status, yield, running =
    coroutine.create, coroutine.resume, coroutine.status, coroutine.yield, coroutine.running

-- The standard libraries are read-only here, and FiveM scripts add to them.
for _, name in { "table", "math", "string", "os", "coroutine", "bit32", "utf8" } do
    host.env[name] = table.clone(host.env[name])
end
host.string_methods(string)
_G = host.env
on, emit, net, register_command, provide, call = nil, nil, nil, nil, nil, nil

function math.tointeger(v)
    v = tonumber(v)
    return if v and v % 1 == 0 then v else nil
end
function math.type(v)
    if raw_type(v) ~= "number" then return nil end
    return if v % 1 == 0 then "integer" else "float"
end
debug = {
    traceback = function(m) return if m == nil then "" else tostring(m) end,
    getinfo = function() return { short_src = me_name, source = "@" .. me_name, currentline = 0, what = "Lua" } end,
}
function collectgarbage(what) return if what == "count" then 0 else nil end

-- vectors -----------------------------------------------------------------

local NAMES = { "x", "y", "z", "w" }
local metas = {}
local function make(n, a, b, c, d)
    local v = { x = a, y = b }
    if n > 2 then v.z = c end
    if n > 3 then v.w = d end
    return setmetatable(v, metas[n])
end
local function size_of(v)
    local m = raw_type(v) == "table" and getmetatable(v)
    return if raw_type(m) == "table" then m.__size else nil
end
local function zip(f)
    return function(a, b)
        local n = size_of(a) or size_of(b)
        local function at(v, k)
            if raw_type(v) == "number" then return v end
            return if size_of(v) then v[k] or 0 else error("a vector can't be combined with a " .. raw_type(v), 3)
        end
        return make(n, f(at(a, "x"), at(b, "x")), f(at(a, "y"), at(b, "y")),
            n > 2 and f(at(a, "z"), at(b, "z")), n > 3 and f(at(a, "w"), at(b, "w")))
    end
end
local SWIZZLE = { x = "x", y = "y", z = "z", w = "w", r = "x", g = "y", b = "z", a = "w" }
for n = 2, 4 do
    metas[n] = {
        __size = n,
        __add = zip(function(a, b) return a + b end),
        __sub = zip(function(a, b) return a - b end),
        __mul = zip(function(a, b) return a * b end),
        __div = zip(function(a, b) return a / b end),
        __unm = function(v) return make(n, -v.x, -v.y, n > 2 and -v.z, n > 3 and -v.w) end,
        __len = function(v)
            return math.sqrt(v.x * v.x + v.y * v.y + (if n > 2 then v.z * v.z else 0) + (if n > 3 then v.w * v.w else 0))
        end,
        __eq = function(a, b)
            return size_of(a) == size_of(b) and a.x == b.x and a.y == b.y and rawget(a, "z") == rawget(b, "z") and rawget(a, "w") == rawget(b, "w")
        end,
        __tostring = function(v)
            local out = {}
            for i = 1, n do out[i] = string.format("%f", v[NAMES[i]]) end
            return `vector{n}({table.concat(out, ", ")})`
        end,
        __index = function(v, k)
            if raw_type(k) == "number" then return NAMES[k] and rawget(v, NAMES[k]) end
            if raw_type(k) ~= "string" then return nil end
            if #k == 1 then
                local s = SWIZZLE[k]
                return if s and s ~= k then rawget(v, s) else nil
            elseif #k <= 4 then
                local p = {}
                for i = 1, #k do
                    local s = SWIZZLE[k:sub(i, i)]
                    local c = s and rawget(v, s)
                    if c == nil then return nil end
                    p[i] = c
                end
                return make(#p, p[1], p[2], p[3], p[4])
            end
            return nil
        end,
    }
end
-- What scripts do thousands of times a frame, without the general way round:
-- two vector3s, or one and a number.
do
    local m, root, get = metas[3], math.sqrt, rawget
    local function three(v)
        if raw_type(v) ~= "table" or getmetatable(v) ~= m then return nil end
        return get(v, "x"), get(v, "y"), get(v, "z")
    end
    local add, sub, mul, div = m.__add, m.__sub, m.__mul, m.__div
    m.__add = function(a, b)
        local ax, ay, az = three(a)
        local bx, by, bz = three(b)
        if not (ax and bx) then return add(a, b) end
        return setmetatable({ x = ax + bx, y = ay + by, z = az + bz }, m)
    end
    m.__sub = function(a, b)
        local ax, ay, az = three(a)
        local bx, by, bz = three(b)
        if not (ax and bx) then return sub(a, b) end
        return setmetatable({ x = ax - bx, y = ay - by, z = az - bz }, m)
    end
    m.__mul = function(a, b)
        if raw_type(a) == "number" then a, b = b, a end
        local x, y, z = three(a)
        if not x or raw_type(b) ~= "number" then return mul(a, b) end
        return setmetatable({ x = x * b, y = y * b, z = z * b }, m)
    end
    m.__div = function(a, b)
        local x, y, z = three(a)
        if not x or raw_type(b) ~= "number" then return div(a, b) end
        return setmetatable({ x = x / b, y = y / b, z = z / b }, m)
    end
    m.__len = function(v)
        local x, y, z = get(v, "x"), get(v, "y"), get(v, "z")
        return root(x * x + y * y + z * z)
    end
end
local function maker(n)
    return function(a, b, c, d)
        local p = {}
        for _, v in { a or 0, b or false, c or false, d or false } do
            local s = v and size_of(v)
            if s then
                for i = 1, s do table.insert(p, v[NAMES[i]]) end
            elseif v then
                if raw_type(v) == "table" then
                    for i = 1, n do table.insert(p, tonumber(v[NAMES[i]] or v[i]) or 0) end
                else
                    table.insert(p, tonumber(v) or error("a vector is made of numbers", 2))
                end
            end
        end
        -- One number fills every part, as in FiveM.
        if #p == 1 and b == nil then p[2], p[3], p[4] = p[1], p[1], p[1] end
        return make(n, p[1] or 0, p[2] or 0, p[3] or 0, p[4] or 0)
    end
end
vector2, vector3, vector4 = maker(2), maker(3), maker(4)
do
    local any, m = vector3, metas[3]
    function vector3(a, b, c)
        if raw_type(a) == "number" and raw_type(b) == "number" and raw_type(c) == "number" then
            return setmetatable({ x = a, y = b, z = c }, m)
        end
        return any(a, b, c)
    end
end
vec2, vec3, vec4 = vector2, vector3, vector4
vec = function(...) return maker(math.clamp(select("#", ...), 2, 4))(...) end
function dot(a, b) return a.x * b.x + a.y * b.y + (a.z or 0) * (b.z or 0) + (a.w or 0) * (b.w or 0) end
function norm(v)
    local l = #v
    return if l > 0 then v / l else v
end
function cross(a, b) return vector3(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x) end
function type(v)
    local n = raw_type(v) == "table" and size_of(v)
    return if n then "vector" .. n else raw_type(v)
end

-- values going out and coming in ------------------------------------------

-- A value as JSON can carry it: lists keep their holes, odd keys become
-- text, functions are left out.
local function clean(v, depth)
    local t = raw_type(v)
    if t == "table" then
        depth = (depth or 0) + 1
        if depth > 32 then error("a value nests too deep (or holds itself)", 0) end
        local most, count, list = 0, 0, true
        for k in next, v do
            count += 1
            if raw_type(k) == "number" and k >= 1 and k % 1 == 0 then most = math.max(most, k) else list = false end
        end
        local out = {}
        if count == 0 then return v end
        if list and most <= count * 2 + 16 then
            for i = 1, most do
                local x = rawget(v, i)
                out[i] = if x == nil then host.null else clean(x, depth)
            end
        else
            for k, x in next, v do out[tostring(k)] = clean(x, depth) end
        end
        return out
    elseif t == "number" then
        return if v ~= v or v == math.huge or v == -math.huge then host.null else v
    elseif t == "string" or t == "boolean" then
        return v
    end
    return host.null
end
local function cleaned(...)
    local n, out = select("#", ...), {}
    for i = 1, n do out[i] = clean((select(i, ...))) end
    return unpack(out, 1, n)
end

-- Numbers in x, y, z (and nothing else) come back as the vector they were.
local function revive(v)
    if raw_type(v) ~= "table" then return v end
    local count, parts = 0, 0
    for k, x in next, v do
        count += 1
        if SWIZZLE[k] == k and raw_type(x) == "number" then parts += 1 end
        if raw_type(x) == "table" then revive(x) end
    end
    if count == parts and count >= 2 and count <= 4 and v.x and v.y and (count < 3 or v.z) then setmetatable(v, metas[count]) end
    return v
end
local function revived(...)
    local n, out = select("#", ...), {}
    for i = 1, n do out[i] = revive((select(i, ...))) end
    return unpack(out, 1, n)
end

json = {
    encode = function(v) return sixm_json.encode(clean(v)) end,
    decode = function(s)
        if raw_type(s) ~= "string" then return nil end
        local ok, v = pcall(sixm_json.decode, s)
        return if ok then revive(v) else nil
    end,
    null = host.null,
}

-- threads -----------------------------------------------------------------

local WAITING = {}
source = if SIDE_SERVER then 0 else ""

-- Runs `co` to its next wait. `source` is the caller's while it runs, as a
-- FiveM handler reads it.
local scheduled = setmetatable({}, {__mode="k"})
local function step(co, what, src, ...)
    scheduled[co]=true
    local before = source
    source = src
    local ok, v = resume(co, ...)
    source = before
    if not ok then
        host.report(`{what}: {v}`)
    elseif status(co) ~= "dead" and v ~= WAITING then
        set_timeout(tonumber(v) or 0, function() step(co, what, src) end)
    end
end
local function spawn(what, src, f, ...)
    if raw_type(f) ~= "function" then error("a function is needed here", 3) end
    step(create(f), what, src, ...)
end

Citizen = {}
if SIDE_SERVER and db and db._scheduler then
    db._scheduler(function()
        local co, src = running(), source
        assert(co and scheduled[co], "db.await requires a scheduled server coroutine")
        return function(...) step(co,"database",src,...) end, WAITING
    end)
    db._scheduler=nil
end
function Citizen.Wait(ms) yield(ms or 0) end
function Citizen.CreateThread(f) set_timeout(0, function() spawn("thread", if SIDE_SERVER then 0 else "", f) end) end
function Citizen.CreateThreadNow(f) spawn("thread", source, f) end
function Citizen.SetTimeout(ms, f)
    return set_timeout(ms or 0, function() spawn("timeout", if SIDE_SERVER then 0 else "", f) end)
end
function Citizen.ClearTimeout(id) clear_timer(id) end
function Citizen.Trace(text) sixm_print((tostring(text):gsub("\n$", ""))) end
function Citizen.InvokeNative() error("sixm: game functions can't be called by their hash", 2) end
Wait, CreateThread, SetTimeout, ClearTimeout = Citizen.Wait, Citizen.CreateThread, Citizen.SetTimeout, Citizen.ClearTimeout

promise = {}
promise.__index = promise
function promise.new(f)
    local p = setmetatable({ state = 0, waiting = {} }, promise)
    if f then f(function(v) p:resolve(v) end, function(v) p:reject(v) end) end
    return p
end
local function settle(p, state, v)
    if p.state ~= 0 then return end
    p.state, p.value = state, v
    for _, f in p.waiting do f() end
    p.waiting = {}
end
function promise:resolve(v) settle(self, 1, v) end
function promise:reject(v) settle(self, 2, v) end
function promise:next(good, bad)
    local after = promise.new()
    local function go()
        local f = if self.state == 1 then good else bad
        if not f then return settle(after, self.state, self.value) end
        local ok, v = pcall(f, self.value)
        settle(after, if ok then 1 else 2, v)
    end
    if self.state ~= 0 then go() else table.insert(self.waiting, go) end
    return after
end
function Citizen.Await(p)
    if p.state == 0 then
        local co, src = running(), source
        table.insert(p.waiting, function() set_timeout(0, function() step(co, "await", src) end) end)
        yield(WAITING)
    end
    if p.state == 2 then error(p.value, 2) end
    return p.value
end

-- events ------------------------------------------------------------------

local handlers, from_net, heard = {}, {}, {}
local cancelled = false

local function run(name, src, ...)
    local list = handlers[name]
    if not list then return end
    for _, entry in table.clone(list) do spawn(name, src, entry.f, ...) end
end

function AddEventHandler(name, f)
    name = tostring(name)
    if raw_type(f) ~= "function" then error(`AddEventHandler("{name}"): a function is needed`, 2) end
    handlers[name] = handlers[name] or {}
    local handle = { name = name, f = f }
    table.insert(handlers[name], { handle = handle, f = f })
    -- Other resources' events reach this one through sixm.
    if not heard[name] then
        heard[name] = true
        sixm_on(name, function(...) run(name, if SIDE_SERVER then 0 else "", revived(...)) end)
    end
    return handle
end
function RemoveEventHandler(h)
    local list = h and handlers[h.name]
    if not list then return end
    for i, entry in list do
        if rawequal(entry.handle, h) then
            table.remove(list, i)
            return
        end
    end
end
function RegisterNetEvent(name, f)
    name = tostring(name)
    if not from_net[name] then
        from_net[name] = true
        sixm_net.on(name, if SIDE_SERVER
            then function(src, ...) run(name, src, revived(...)) end
            else function(...) run(name, 65535, revived(...)) end)
    end
    if f then return AddEventHandler(name, f) end
    return nil
end
RegisterServerEvent = RegisterNetEvent

-- FiveM's chat, as sixm's chat box shows it.
local function chat_line(name, ...)
    local a, b, c = ...
    if name == "chatMessage" then
        return { kind = "system", text = (if a and a ~= "" then tostring(a) .. ": " else "") .. tostring(if c == nil then b else c) }
    elseif raw_type(a) == "table" then
        local out = {}
        for _, part in a.args or { a.template or "" } do table.insert(out, tostring(part)) end
        return { kind = "system", text = table.concat(out, ": ") }
    end
    return { kind = "system", text = tostring(a) }
end
local CHAT = { ["chat:addMessage"] = true, chatMessage = true }

-- The chat box's command suggestions this resource gave, so they can be
-- taken back when it stops: the chat cannot tell which resource sent one.
-- A resource has up to SUGGESTED_MOST at a time; past that its new ones are
-- not passed on, as the chat box keeps no more than that either.
local SUGGESTED_MOST = 256
local suggestion_name = __chat_suggestion_name
local suggested, suggested_count = {}, 0
local function suggestion(name, a)
    a = suggestion_name(a)
    if a == nil then return false end
    if name == "chat:removeSuggestion" then
        if suggested[a] then
            suggested[a] = nil
            suggested_count -= 1
        end
    elseif not suggested[a] then
        if suggested_count >= SUGGESTED_MOST then return false end
        suggested[a] = true
        suggested_count += 1
    end
    return true
end

local function dispatch(name, ...)
    run(name, source, ...)
    if CHAT[name] and not SIDE_SERVER then
        host.others("chat:add", chat_line(name, ...))
    elseif (name == "chat:addSuggestion" or name == "chat:removeSuggestion") and not SIDE_SERVER then
        if suggestion(name, (...)) then
            host.others(name, cleaned(...))
        else
            -- The chat cap bounds only what chat consumes. The same
            -- event is still delivered once to every other listener.
            host.others_except("chat", name, cleaned(...))
        end
    else
        host.others(name, cleaned(...))
    end
end

-- Only synchronous handlers can change this call's result. A nested
-- trigger publishes its own status without replacing its caller's flag.
local last_cancelled = false
function TriggerEvent(name, ...)
    local outer = cancelled
    cancelled, last_cancelled = false, false
    local ok, err = pcall(dispatch, name, ...)
    last_cancelled, cancelled = cancelled, outer
    if not ok then error(err, 0) end
    return not last_cancelled
end
function CancelEvent() cancelled, last_cancelled = true, true end
function WasEventCanceled() return last_cancelled end

if SIDE_SERVER then
    function TriggerClientEvent(name, target, ...)
        target = tonumber(target) or error(`TriggerClientEvent("{name}"): who to? (a player's id, or -1)`, 2)
        if CHAT[name] then sixm_net.emit(target, "chat:add", chat_line(name, ...)) end
        sixm_net.emit(target, name, cleaned(...))
    end
    function TriggerLatentClientEvent(name, target, _, ...) TriggerClientEvent(name, target, ...) end
else
    function TriggerServerEvent(name, ...) sixm_net.emit(name, cleaned(...)) end
    function TriggerLatentServerEvent(name, _, ...) TriggerServerEvent(name, ...) end
end

-- commands and keys -------------------------------------------------------

local commands = {}
function RegisterCommand(name, f, restricted)
    commands[name:lower()] = f
    sixm_register(name, function(src, args, raw)
        spawn("/" .. name, if SIDE_SERVER then src else "", f, if SIDE_SERVER then src else 0, args, raw)
    end, { restricted = restricted == true, help = "" })
end
function ExecuteCommand(line) sixm_execute(line) end

-- resource facts and what a resource keeps --------------------------------

function GetCurrentResourceName() return me_name end
function GetInvokingResource() return me_name end
function GetResourceMetadata(res, key, i)
    local list = res == me_name and host.meta[key]
    return if list then list[(i or 0) + 1] else nil
end
function GetNumResourceMetadata(res, key)
    local list = res == me_name and host.meta[key]
    return if list then #list else 0
end
function GetResourceState(res) return if res == me_name then "started" else "missing" end
function GetResourcePath(res) return res end
function LoadResourceFile(res, path)
    if res ~= me_name then return nil end
    return if SIDE_SERVER then host.read(path) else sixm_files.read(path)
end
function SaveResourceFile(res, path, data)
    return SIDE_SERVER and res == me_name and host.write(path, tostring(data))
end

local function kvp_number(key)
    local v = host.kvp_get(key)
    return if raw_type(v) == "number" then v else 0
end
function GetResourceKvpString(key)
    local v = host.kvp_get(key)
    return if raw_type(v) == "string" then v else nil
end
function GetResourceKvpInt(key) return math.floor(kvp_number(key)) end
function GetResourceKvpFloat(key) return kvp_number(key) end
function SetResourceKvp(key, v) host.kvp_set(key, tostring(v)) end
function SetResourceKvpInt(key, v) host.kvp_set(key, math.floor(tonumber(v) or 0)) end
function SetResourceKvpFloat(key, v) host.kvp_set(key, tonumber(v) or 0) end
function DeleteResourceKvp(key) host.kvp_set(key, nil) end
SetResourceKvpNoSync, SetResourceKvpIntNoSync, SetResourceKvpFloatNoSync, DeleteResourceKvpNoSync =
    SetResourceKvp, SetResourceKvpInt, SetResourceKvpFloat, DeleteResourceKvp
local finds, next_find = {}, 0
function StartFindKvp(prefix)
    local keys = {}
    for _, k in host.kvp_keys() do
        if k:sub(1, #prefix) == prefix then table.insert(keys, k) end
    end
    next_find += 1
    finds[next_find] = keys
    return next_find
end
function FindKvp(h) return if finds[h] then table.remove(finds[h], 1) else nil end
function EndFindKvp(h) if finds[h] then finds[h] = nil end end

-- The server's [convars] (the game's copy leaves out the server-only ones).
function GetConvar(name, default)
    local v = host.convars[name]
    return if v == nil then default else v
end
-- A value that is no finite number (`inf`, `nan`) is no number here.
local function convar_number(name)
    local n = tonumber(host.convars[name])
    return if n and n - n == 0 then n else nil
end
function GetConvarFloat(name, default)
    return convar_number(name) or default
end
function GetConvarInt(name, default)
    local n = convar_number(name)
    return if n then math.floor(n) else default
end
function GetConvarBool(name, default)
    local v = host.convars[name]
    v = if v then v:lower() else v
    if v == "true" or v == "1" then return true end
    if v == "false" or v == "0" then return false end
    return default
end
function SetConvar() end
function SetConvarReplicated() end
function GetGameTimer() return math.floor(sixm_now() * 1000) end
function IsDuplicityVersion() return SIDE_SERVER end
function GetGameName() return "sixm" end

-- Distances and random numbers: plain maths, nothing kept between calls.
local function numbers(name, ...)
    for i = 1, select("#", ...) do
        if raw_type((select(i, ...))) ~= "number" then error(`{name}: argument {i} must be a number`, 3) end
    end
end
function GetDistanceBetweenCoords(x1, y1, z1, x2, y2, z2, use_z)
    numbers("GetDistanceBetweenCoords", x1, y1, z1, x2, y2, z2)
    local dz = if use_z then z2 - z1 else 0
    return math.sqrt((x2 - x1) ^ 2 + (y2 - y1) ^ 2 + dz ^ 2)
end
function Vdist(x1, y1, z1, x2, y2, z2)
    numbers("Vdist", x1, y1, z1, x2, y2, z2)
    return math.sqrt((x2 - x1) ^ 2 + (y2 - y1) ^ 2 + (z2 - z1) ^ 2)
end
function Vdist2(x1, y1, z1, x2, y2, z2)
    numbers("Vdist2", x1, y1, z1, x2, y2, z2)
    return (x2 - x1) ^ 2 + (y2 - y1) ^ 2 + (z2 - z1) ^ 2
end
-- An empty range (`b <= a`) gives `a`, not an error.
function GetRandomIntInRange(a, b)
    numbers("GetRandomIntInRange", a, b)
    a, b = math.floor(a), math.floor(b)
    return if b > a then a + math.floor(math.random() * (b - a)) else a
end
function GetRandomFloatInRange(a, b)
    numbers("GetRandomFloatInRange", a, b)
    if not (b > a) then return a end
    local v = a + math.random() * (b - a)
    return if v < b then v else a
end

function joaat(text)
    local h = 0
    for i = 1, #text do
        local c = text:byte(i)
        if c >= 65 and c <= 90 then c += 32 end
        h = bit32.band(h + c, 0xffffffff)
        h = bit32.band(h + bit32.lshift(h, 10), 0xffffffff)
        h = bit32.bxor(h, bit32.rshift(h, 6))
    end
    h = bit32.band(h + bit32.lshift(h, 3), 0xffffffff)
    h = bit32.bxor(h, bit32.rshift(h, 11))
    h = bit32.band(h + bit32.lshift(h, 15), 0xffffffff)
    return if h >= 0x80000000 then h - 0x100000000 else h
end
function GetHashKey(text) return if raw_type(text) == "number" then text else joaat(tostring(text)) end

-- A server's scripts don't reach the internet from sixm: the request fails,
-- as it would with no connection.
local told = false
function PerformHttpRequest(_, cb)
    if not told then
        told = true
        sixm_print("web requests are off in sixm: answering as if there was no connection")
    end
    if cb then Citizen.SetTimeout(0, function() cb(0, nil, {}) end) end
end

-- exports: this resource's own are also provided to the other resources of
-- its side, which reach them with `exports[res]:name(...)`. A name sixm does
-- not provide (too long, or past the most) stays this resource's own.
local mine = {}
local function own_export(name)
    return mine[name] or (table.find(host.exports, name) and host.env[name]) or nil
end
local function offer(name, f)
    local ok, why = pcall(sixm_provide, name, f)
    if not ok then host.report(`export {name} is for this resource only: {why}`) end
end
for _, name in host.exports do
    offer(name, function(...)
        local f = host.env[name]
        if not f then error(`export {name} is not defined`, 2) end
        return f(...)
    end)
end
exports = setmetatable({}, {
    __call = function(_, name, f)
        mine[name] = f
        offer(name, f)
    end,
    __index = function(_, res)
        return setmetatable({}, {
            __index = function(_, name)
                return function(_, ...)
                    if res == me_name then
                        local f = own_export(name)
                        if not f then error(`no export {name} in resource {res}`, 2) end
                        return f(...)
                    end
                    return host.call(res, name, ...)
                end
            end,
        })
    end,
})

-- the server's players ----------------------------------------------------

-- A player id as the host's `player` takes it: a whole number from 0. FiveM
-- scripts pass -1, 0, nil or text for "nobody": those find nobody, never raise.
local function player_id(id)
    local n = tonumber(id)
    return if n and n >= 0 and n <= 0xffffffff and n % 1 == 0 then n else nil
end

if SIDE_SERVER then
    local sixm_players, sixm_player, sixm_kick, sixm_admin = players, player, kick, is_admin
    players, player, kick = nil, nil, nil
    function GetPlayers()
        local out = {}
        for _, p in sixm_players() do table.insert(out, tostring(p.id)) end
        return out
    end
    function GetNumPlayerIndices() return #sixm_players() end
    function GetPlayerFromIndex(i)
        local p = sixm_players()[i + 1]
        return if p then tostring(p.id) else nil
    end
    local function who(id)
        local n = player_id(id)
        return if n then sixm_player(n) else nil
    end
    function GetPlayerName(id)
        local p = who(id)
        return if p then p.name else nil
    end
    function GetPlayerIdentifiers(id)
        local p = who(id)
        if not p then return {} end
        local out = { "license:" .. p.key }
        -- A player signed in with Fluxer also has their account id, as `player(id).fluxer.id`
        -- gives it: the form `ban` takes. Only digits, as there.
        local account = p.fluxer
        if account and raw_type(account.id) == "string" and account.id:match("^%d+$") then
            table.insert(out, "fluxer:" .. account.id)
        end
        return out
    end
    function GetNumPlayerIdentifiers(id) return #GetPlayerIdentifiers(id) end
    function GetPlayerIdentifier(id, i) return GetPlayerIdentifiers(id)[(i or 0) + 1] end
    function GetPlayerIdentifierByType(id, kind)
        local prefix = kind .. ":"
        for _, one in GetPlayerIdentifiers(id) do
            if one:sub(1, #prefix) == prefix then return one end
        end
        return nil
    end
    function GetPlayerEndpoint() return "" end
    function GetPlayerPing(id)
        local p = who(id)
        return if p and p.ping then p.ping else 0
    end
    function DropPlayer(id, why) return sixm_kick(tonumber(id) or 0, why) end
    function IsPlayerAceAllowed(id) return sixm_admin(tonumber(id) or -1) end
    function IsPrincipalAceAllowed() return false end
    -- A player's ped, as the server knows it: where they are.
    function GetPlayerPed(id) return if who(id) then 0x10000 + tonumber(id) else 0 end
    function DoesEntityExist(e) return e ~= nil and e > 0x10000 and who(e - 0x10000) ~= nil end
    function GetEntityCoords(e)
        local p = who((e or 0) - 0x10000)
        return if p and p.pos then vector3(p.pos.x, p.pos.y, p.pos.z) else vector3(0, 0, 0)
    end

    sixm_on("player_joined", function(p) run("playerJoining", p.id, tostring(p.id)) end)
    sixm_on("player_left", function(p) run("playerDropped", p.id, "left") end)
end

sixm_on("resource_started", function(name)
    run("onResourceStart", source, name)
    run("onResourceStarting", source, name)
    run(if SIDE_SERVER then "onServerResourceStart" else "onClientResourceStart", source, name)
    if not SIDE_SERVER then run("playerSpawned", source, {}) end
end)
sixm_on("resource_stopping", function()
    for name in next, suggested do host.others("chat:removeSuggestion", name) end
    run("onResourceStop", source, me_name)
    run(if SIDE_SERVER then "onServerResourceStop" else "onClientResourceStop", source, me_name)
end)

if SIDE_SERVER then return end

-- the game's side ---------------------------------------------------------

local KEYS = { RETURN = "enter", BACK = "backspace", OEM_3 = "grave", LMENU = "lalt", LCONTROL = "ctrl", LSHIFT = "shift",
    PAGEUP = "pageup", PAGEDOWN = "pagedown", ADD = "numpadadd", SUBTRACT = "numpadsubtract", MULTIPLY = "numpadmultiply",
    DIVIDE = "numpaddivide", DECIMAL = "numpaddecimal" }
local maps = {}
function RegisterKeyMapping(command, _, mapper, key)
    if tostring(mapper):lower() ~= "keyboard" or raw_type(key) ~= "string" or key == "" then return end
    local name = KEYS[key:upper()] or key:lower()
    if not sixm_input.has_key(name) then
        sixm_print(`/{command}: sixm has no key called {key}, so it has no key here (type the command instead)`)
        return
    end
    maps[command:lower()] = { key = name, command = command, held = false }
end
local function press(line)
    local f = commands[line:lower()]
    if f then spawn("/" .. line, "", f, 0, {}, line) else sixm_execute(line) end
end
sixm_on("tick", function()
    local busy = sixm_input.overlay_busy()
    for _, b in maps do
        if b.command:sub(1, 1) == "+" then
            local down = not busy and sixm_input.down(b.key)
            if down ~= b.held then
                b.held = down
                press((if down then "+" else "-") .. b.command:sub(2))
            end
        elseif not busy and sixm_input.pressed(b.key) then
            press(b.command)
        end
    end
end)

local page_send, page_on = SendNUIMessage, RegisterNUICallback
if page_send then
    function SendNUIMessage(v) return page_send(clean(v)) end
    function SendNuiMessage(text) return page_send(clean(json.decode(text))) end
    function RegisterNUICallback(name, f)
        page_on(name, function(data, cb)
            spawn("page " .. name, "", f, revive(data), function(v) cb(clean(if v == nil then {} else v)) end)
        end)
    end
    function RegisterNuiCallbackType(name)
        RegisterNUICallback(name, function(data, cb) run("__cfx_nui:" .. name, "", data, cb) end)
    end
    RegisterNuiCallback, RegisterNUICallbackType = RegisterNUICallback, RegisterNuiCallbackType
else
    -- No page: what would go to one goes nowhere.
    function SendNUIMessage() return false end
    SendNuiMessage = SendNUIMessage
    function RegisterNUICallback() end
    RegisterNuiCallback, RegisterNuiCallbackType = RegisterNUICallback, RegisterNUICallback
    function SetNuiFocus() end
    function SetNuiFocusKeepInput() end
    function IsNuiFocused() return false end
end

-- Notices: FiveM builds them from parts; sixm shows the text.
local note, last_note, last_at = "", "", -10
local function plain(text) return (text:gsub("~[%w_]-~", "")) end
local function show_note(ms)
    local text = plain(note)
    note = ""
    -- Scripts draw a help line every frame: say it once.
    if text == "" or (text == last_note and sixm_now() - last_at < 3) then
        if text == last_note then last_at = sixm_now() end
        return
    end
    last_note, last_at = text, sixm_now()
    sixm_ui.notify(text, ms)
end
local function begin_note() note = "" end
local function add_note(text) note ..= tostring(text) end
SetNotificationTextEntry, BeginTextCommandThefeedPost, BeginTextCommandDisplayHelp, SetTextComponentFormat = begin_note, begin_note, begin_note, begin_note
BeginTextCommandPrint = begin_note
AddTextComponentSubstringPlayerName, AddTextComponentString, AddTextComponentSubstringTextLabel, AddTextComponentInteger = add_note, add_note, add_note, add_note
function DrawNotification() show_note(5000) end
EndTextCommandThefeedPostTicker, EndTextCommandThefeedPostMessagetext = DrawNotification, DrawNotification
function EndTextCommandDisplayHelp() show_note(4000) end
DisplayHelpTextFromStringLabel = EndTextCommandDisplayHelp
function EndTextCommandPrint(ms) show_note(ms) end

-- Text drawn on the screen each frame: not shown yet, and not an error.
local function nothing() end
for _, name in { "SetTextFont", "SetTextProportional", "SetTextScale", "SetTextColour", "SetTextDropShadow", "SetTextEdge",
    "SetTextCentre", "SetTextOutline", "SetTextDropshadow", "SetTextWrap", "SetTextRightJustify", "SetTextJustification" } do
    host.env[name] = nothing
end
SetTextEntry, BeginTextCommandDisplayText = begin_note, begin_note
DrawText, EndTextCommandDisplayText = begin_note, begin_note

-- Players: a player's index is their id on the server.
local sixm_me, sixm_players, sixm_player = me, players, player
me, players, player = nil, nil, nil
function PlayerId()
    local m = sixm_me()
    return if m then m.id else 0
end
function GetPlayerServerId(i) return if i and i >= 0 then i else 0 end
local function who(id)
    local n = player_id(id)
    return if n then sixm_player(n) else nil
end
function GetPlayerFromServerId(id)
    local n = player_id(id)
    return if n and sixm_player(n) then n else -1
end
function GetActivePlayers()
    local out = {}
    for _, p in sixm_players() do table.insert(out, p.id) end
    return out
end
function NetworkIsPlayerActive(i) return who(i) ~= nil end
function GetPlayerName(i)
    local p = who(i)
    return if p then p.name else "**Invalid**"
end
function NetworkIsSessionStarted() return sixm_me() ~= nil end

-- Marks on entities: kept in this game only, other players don't see them yet.
local decor, marks = {}, {}
function DecorRegister(name, kind) decor[name] = kind end
function DecorIsRegisteredAsType(name, kind) return decor[name] == kind end
function DecorExistOn(e, name) return marks[e] ~= nil and marks[e][name] ~= nil end
function DecorRemove(e, name)
    if marks[e] then marks[e][name] = nil end
    return true
end
local function set_mark(e, name, v)
    if decor[name] == nil or not e or e == 0 then return false end
    marks[e] = marks[e] or {}
    marks[e][name] = v
    return true
end
DecorSetBool, DecorSetInt, DecorSetFloat = set_mark, set_mark, set_mark
local function get_mark(default)
    return function(e, name)
        local v = marks[e] and marks[e][name]
        return if v == nil then default else v
    end
end
DecorGetBool, DecorGetInt, DecorGetFloat = get_mark(false), get_mark(0), get_mark(0)

-- The game's own functions, given by the host when it has them: plain
-- numbers in and out, made into FiveM's shapes here.
local game = host.game
if not game then return end
for name, f in game do
    if name:sub(1, 1) ~= "_" then host.env[name] = f end
end
for _, name in { "GetEntityCoords", "GetEntityVelocity", "GetEntityRotation", "GetOffsetFromEntityInWorldCoords", "GetEntityForwardVector",
        "GetGameplayCamCoord", "GetGameplayCamRot", "GetFinalRenderedCamCoord", "GetFinalRenderedCamRot" } do
    local f = game[name]
    if f then
        host.env[name] = function(...)
            local x, y, z = f(...)
            return vector3(x, y, z)
        end
    end
end
if game.GetModelDimensions then
    function GetModelDimensions(model)
        local a, b, c, x, y, z = game.GetModelDimensions(model)
        return vector3(a, b, c), vector3(x, y, z)
    end
end
if game.GetShapeTestResult then
    function GetShapeTestResult(ray)
        local state, hit, x, y, z, a, b, c, entity = game.GetShapeTestResult(ray)
        return state, hit, vector3(x, y, z), vector3(a, b, c), entity
    end
end
local POOLS = { CVehicle = "_vehicles", CPed = "_peds", CObject = "_objects" }
function GetGamePool(name)
    local f = POOLS[name] and game[POOLS[name]]
    return if f then f() else {}
end
local walks = {}
local function walk(pool)
    local function first()
        local list = GetGamePool(pool)
        local h = #walks + 1
        walks[h] = { list = list, at = 1 }
        return h, list[1] or 0
    end
    local function following(h)
        local w = walks[h]
        if not w then return false, 0 end
        w.at += 1
        local e = w.list[w.at]
        return e ~= nil, e or 0
    end
    return first, following, function(h) walks[h] = nil end
end
FindFirstVehicle, FindNextVehicle, EndFindVehicle = walk("CVehicle")
FindFirstPed, FindNextPed, EndFindPed = walk("CPed")
FindFirstObject, FindNextObject, EndFindObject = walk("CObject")
