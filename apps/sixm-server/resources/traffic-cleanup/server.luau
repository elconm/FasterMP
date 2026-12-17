--!strict
-- Keeps a busy server's streets moving, without anyone seeing a car vanish.
--
-- Off until an admin types /trafficclean on. Then, every few seconds:
--
-- 1. Stuck traffic. A game's own car with a driver that has not moved for a
--    while, with no player near it, is taken away by the game that runs it.
--    Cars stuck in a jam (several stuck together) go sooner than one alone.
--    That game has the last say: never a car on its screen, near its player
--    or with a player aboard (games older than this resource's build ignore
--    the request, and their cars stay).
-- 2. Abandoned cars. A car a player or a script made, empty and still for
--    minutes with no player near it, is removed for everyone.
-- 3. Busy servers. With many players in, there is less traffic everywhere
--    (world.set_traffic), and back to the server's own amount when it quietens.
--
-- Nothing near a player is touched: by default 120 m, past where a jam's
-- tail can be told apart, and the game's own check keeps what is on screen.

local EVERY_MS = 5000
-- Moved less than this (m) since it was last seen moving: standing.
local STILL_M = 4
-- Stuck drivers this close (m) to each other are one jam.
local JAM_M = 35
-- A driver isn't asked about twice within this (s).
local ASK_AGAIN = 30
-- At most this many drivers asked of one game a pass.
local ASK_MOST = 8
-- An owner that said nothing for this long (s): where it is is not known.
local QUIET_MOST = 10

local DEFAULTS = {
	enabled = false,
	-- No player within this (m) of a car, in its zone.
	keep_near = 120,
	-- A driver alone, standing this long (s).
	stuck = 90,
	-- A driver in a jam of `jam_size` or more standing, this long (s).
	jam = 45,
	jam_size = 4,
	-- A player's or script's car, empty and still this long (minutes); 0 off.
	abandoned = 10,
	-- With this many players in, traffic is the server's amount times
	-- `busy_traffic`; 0 off.
	busy_players = 24,
	busy_traffic = 0.6,
}

type Settings = typeof(DEFAULTS)

local settings: Settings = table.clone(DEFAULTS)
do
	local saved = store.get("settings")
	if type(saved) == "table" then
		for k, v in saved do
			if DEFAULTS[k] ~= nil and type(v) == type(DEFAULTS[k]) then
				(settings :: any)[k] = v
			end
		end
	end
end

-- Where each object was last seen moving, and when: id -> {x, y, z, at}.
local seen: { [number]: { x: number, y: number, z: number, at: number } } = {}
-- When each driver was last asked about.
local asked: { [number]: number } = {}
-- The server's own traffic amount, while ours is lowered; nil otherwise.
local base_traffic: number? = nil
local totals = { asked = 0, removed = 0 }

local function tell(src: number, text: string)
	if src == 0 then
		print(text)
	else
		notice(src, text)
	end
end

local function dist(a: any, b: any): number
	local dx, dy, dz = a.x - b.x, a.y - b.y, a.z - b.z
	return math.sqrt(dx * dx + dy * dy + dz * dz)
end

-- Players with a known place, by zone. A zone with anyone whose place is not
-- known is left alone this pass: that player could be anywhere.
local function places(): ({ [number]: { any } }, { [number]: boolean })
	local by_zone: { [number]: { any } } = {}
	local unsure: { [number]: boolean } = {}
	for _, p in players() do
		local zone = p.zone or 0
		if p.pos then
			by_zone[zone] = by_zone[zone] or {}
			table.insert(by_zone[zone], p.pos)
		else
			unsure[zone] = true
		end
	end
	return by_zone, unsure
end

local function nobody_near(o: any, by_zone: { [number]: { any } }, unsure: { [number]: boolean }): boolean
	if unsure[o.zone] then
		return false
	end
	for _, at in by_zone[o.zone] or {} do
		if dist(at, o.pos) < settings.keep_near then
			return false
		end
	end
	return true
end

-- Seconds standing: how long since it last moved STILL_M.
local function standing(o: any, t: number): number
	local s = seen[o.id]
	if not s or dist(s, o.pos) > STILL_M then
		seen[o.id] = { x = o.pos.x, y = o.pos.y, z = o.pos.z, at = t }
		return 0
	end
	return t - s.at
end

local function thin_when_busy()
	local wanted = settings.enabled and settings.busy_players > 0 and #players() >= settings.busy_players
	if wanted and not base_traffic then
		local base = world.get().traffic
		local ok, why = world.set_traffic(math.clamp(base * settings.busy_traffic, 0, 1))
		if ok then
			base_traffic = base
			print(string.format("busy: traffic %.2f -> %.2f", base, base * settings.busy_traffic))
		else
			print("busy: traffic not lowered: " .. tostring(why))
		end
	-- A few players' leeway, so it doesn't flip back and forth at the line.
	elseif base_traffic and (not wanted and #players() < settings.busy_players - 3 or not settings.enabled or settings.busy_players == 0) then
		world.set_traffic(base_traffic)
		print(string.format("quiet: traffic back to %.2f", base_traffic))
		base_traffic = nil
	end
end

local function pass()
	thin_when_busy()
	if not settings.enabled then
		-- Off: no clock runs on, so turning it on starts every count afresh.
		seen = {}
		return
	end
	local t = now()
	local by_zone, unsure = places()
	local all = objects()
	local alive: { [number]: boolean } = {}
	-- Drivers standing long enough to be worth a look, and cars left behind.
	local stuck: { any } = {}
	local removed = 0
	for _, o in all do
		alive[o.id] = true
		-- A car's clock counts only time seen empty and still: anyone aboard,
		-- or a position we can't trust, starts it again.
		if o.kind == "vehicle" and (o.riders > 0 or not o.quiet or o.quiet >= QUIET_MOST) then
			seen[o.id] = nil
		end
		local still = standing(o, t)
		if o.kind == "ped" and o.driving and o.riders == 0 and o.quiet and o.quiet < QUIET_MOST then
			if still >= math.min(settings.jam, settings.stuck) then
				table.insert(stuck, { o = o, still = still })
			end
		elseif o.kind == "vehicle" and not o.ambient and settings.abandoned > 0 and o.riders == 0
			and still >= settings.abandoned * 60 and nobody_near(o, by_zone, unsure) then
			if remove_object(o.id) then
				removed += 1
				seen[o.id] = nil
			end
		end
	end
	for id in seen do
		if not alive[id] then
			seen[id] = nil
			asked[id] = nil
		end
	end

	-- A stuck driver among others is a jam: those go sooner.
	local ask: { [number]: { any } } = {}
	for _, s in stuck do
		local o = s.o
		local together = 0
		for _, other in stuck do
			if other.o.zone == o.zone and dist(other.o.pos, o.pos) <= JAM_M then
				together += 1
			end
		end
		local long_enough = s.still >= (if together >= settings.jam_size then settings.jam else settings.stuck)
		if long_enough and (not asked[o.id] or t - asked[o.id] >= ASK_AGAIN) and nobody_near(o, by_zone, unsure) then
			ask[o.owner] = ask[o.owner] or {}
			table.insert(ask[o.owner], s)
		end
	end
	local sent = 0
	for owner, list in ask do
		-- The longest standing first.
		table.sort(list, function(a, b)
			return a.still > b.still
		end)
		local ids = {}
		for i = 1, math.min(#list, ASK_MOST) do
			local id = list[i].o.id
			table.insert(ids, id)
			asked[id] = t
		end
		net.emit(owner, "sixm:traffic_clear", ids)
		sent += #ids
	end
	totals.asked += sent
	totals.removed += removed
	if sent > 0 or removed > 0 then
		print(string.format("asked about %d stuck drivers, removed %d abandoned cars", sent, removed))
	end
end

set_interval(EVERY_MS, pass)

on("resource_stopping", function()
	if base_traffic then
		world.set_traffic(base_traffic)
	end
end)

local function save()
	store.set("settings", settings)
end

local function show(src: number)
	local s = settings
	tell(src, string.format(
		"traffic cleanup %s. Nothing within %d m of a player. Stuck drivers after %d s (%d s in a jam of %d). "
			.. "Abandoned cars after %s. Less traffic (x%.2f) with %s. So far: %d drivers asked about, %d cars removed.",
		if s.enabled then "on" else "off", s.keep_near, s.stuck, s.jam, s.jam_size,
		if s.abandoned > 0 then s.abandoned .. " min" else "never",
		s.busy_traffic, if s.busy_players > 0 then s.busy_players .. "+ players" else "never",
		totals.asked, totals.removed))
end

-- What each setting may be, for /trafficclean set.
local LIMITS: { [string]: { number } } = {
	keep_near = { 60, 400 },
	stuck = { 20, 900 },
	jam = { 15, 900 },
	jam_size = { 2, 20 },
	abandoned = { 0, 240 },
	busy_players = { 0, 1000 }, -- 0 (never) or 4 and up
	busy_traffic = { 0, 1 },
}

register_command("trafficclean", function(src, args)
	if not is_admin(src) then
		return tell(src, "Only an admin can change traffic cleanup.")
	end
	local what = string.lower(args[1] or "")
	if what == "on" or what == "off" then
		settings.enabled = what == "on"
		save()
		thin_when_busy()
		print("#" .. src .. " turned traffic cleanup " .. what)
	elseif what == "set" then
		local key, value = string.lower(args[2] or ""), tonumber(args[3] or "")
		local limit = LIMITS[key]
		-- busy_players 1-3 could never drop 3 below the line to put traffic back.
		if key == "busy_players" and value and value > 0 and value < 4 then
			value = nil
		end
		if not limit or not value or value < limit[1] or value > limit[2] then
			local keys = {}
			for k, l in LIMITS do
				table.insert(keys, string.format("%s (%g-%g)", k, l[1], l[2]))
			end
			table.sort(keys)
			return tell(src, "Try /trafficclean set <name> <number>: " .. table.concat(keys, ", "))
		end
		(settings :: any)[key] = value
		save()
		-- A new line for busy: let the next pass decide again.
		if key == "busy_players" or key == "busy_traffic" then
			if base_traffic then
				world.set_traffic(base_traffic)
				base_traffic = nil
			end
			thin_when_busy()
		end
		print("#" .. src .. " set traffic cleanup " .. key .. " to " .. value)
	elseif what == "reset" then
		local on = settings.enabled
		settings = table.clone(DEFAULTS)
		settings.enabled = on
		save()
		if base_traffic then
			world.set_traffic(base_traffic)
			base_traffic = nil
		end
		thin_when_busy()
	elseif what ~= "" then
		return tell(src, "Try /trafficclean on, off, set <name> <number> or reset")
	end
	show(src)
end, {
	restricted = true,
	help = "keeps busy streets moving: /trafficclean on|off|set|reset",
	usage = "/trafficclean [on | off | set <name> <number> | reset]",
	details = {
		"nothing: what it does now",
		"on / off: turn it on or off (kept between restarts)",
		"set keep_near 150: nothing within 150 m of a player is touched",
		"set stuck 90 / set jam 45 / set jam_size 4: when stuck traffic goes",
		"set abandoned 10: empty player cars after 10 minutes (0 never)",
		"set busy_players 24 / set busy_traffic 0.6: less traffic when busy",
		"reset: every number back to its default",
	},
	complete = { { "on", "off", "set", "reset" }, { "keep_near", "stuck", "jam", "jam_size", "abandoned", "busy_players", "busy_traffic" } },
})
