-- God mode for admins: their own character can't be hurt. The server
-- decides who has it; the game only does what it is told, and says
-- whether it could. /clearwanted, for admins too, takes their own stars;
-- /neverwanted keeps them at 0.
local gods, asked, serial = {}, {}, 0

-- God mode's lines stand out in yellow (games from before colour show them as usual).
local YELLOW = {255, 214, 0}

local function say(id, text, color)
	net.emit(id, "chat:add", {kind="system", text=text, color=color})
end

local function set(id, want)
	gods[id] = want or nil
	net.emit(id, "god:set", want)
end

register_command("god", function(src, args)
	if src <= 0 then return print("Use /god in the game: it is for your own character.") end
	if not player(src) then return end
	if not is_admin(src) then return say(src, "Admin access required.") end
	local word = args[1] and string.lower(args[1])
	local want
	if word == nil then
		want = not gods[src]
	elseif word == "on" or word == "off" then
		want = word == "on"
	else
		return say(src, "Usage: /god [on|off]")
	end
	set(src, want)
	-- Chat says so once the game answers.
	serial += 1
	local n = serial
	asked[src] = {want=want, n=n}
	set_timeout(5000, function()
		if asked[src] and asked[src].n == n then
			asked[src] = nil
			-- Asked, not confirmed: an off the game failed to do stays here.
			say(src, "God mode " .. (if want then "on" else "off") .. " was requested, but your game hasn't confirmed it yet.", YELLOW)
		end
	end)
end, {restricted=true, help="God mode for yourself: /god [on|off]", usage="/god [on|off]",
	details={"no value: switches it on or off", "on or off: sets it"}, complete={{"on", "off"}}})

-- The game's answer: whether it could. It never turns god mode on.
net.on("god:done", function(src, want, ok)
	local a = asked[src]
	if not a or a.want ~= want then return end
	asked[src] = nil
	if ok ~= true then
		gods[src] = nil
		return say(src, "Your game can't do god mode: update FasterMP.")
	end
	say(src, if want then "God mode is on: you can't be hurt." else "God mode is off.", YELLOW)
end)

-- The game started its side again (a restart there): it is told again.
local never = {} -- /neverwanted, below
net.on("god:hello", function(src)
	if not player(src) or not is_admin(src) then return end
	if gods[src] then net.emit(src, "god:set", true) end
	if never[src] then net.emit(src, "wanted:never", true) end
end)

-- An admin no longer: it goes.
set_interval(1000, function()
	for id in gods do
		if not player(id) then
			gods[id], asked[id] = nil, nil
		elseif not is_admin(id) then
			set(id, false)
			asked[id] = nil
			say(id, "God mode is off: you are not an admin now.", YELLOW)
		end
	end
	for id in never do
		if not player(id) then
			never[id] = nil
		elseif not is_admin(id) then
			never[id] = nil
			net.emit(id, "wanted:never", false)
			say(id, "Never wanted is off: you are not an admin now.", YELLOW)
		end
	end
end)

-- Clears the admin's own wanted level and the chase. The game says whether
-- it could: only in free roam, with a character.
register_command("clearwanted", function(src)
	if src <= 0 then return print("Use /clearwanted in the game: it is for your own character.") end
	if not player(src) then return end
	if not is_admin(src) then return say(src, "Admin access required.") end
	net.emit(src, "wanted:clear")
end, {restricted=true, help="Clears your own wanted level and heat", usage="/clearwanted"})

net.on("wanted:cleared", function(src, ok, why)
	if not player(src) or not is_admin(src) then return end
	if ok == true then
		say(src, "Clearing your wanted level: the police back off in a moment.")
	elseif why == "old" then
		say(src, "Your game can't clear your wanted level: update FasterMP.")
	else
		say(src, "Your wanted level can only be cleared in free roam.")
	end
end)

-- /neverwanted: the admin's own stars stay at 0 (and heat is cleared) until
-- it is off. The game says whether it can; it holds it in free roam only.

local function set_never(id, want)
	never[id] = want or nil
	net.emit(id, "wanted:never", want)
end

register_command("neverwanted", function(src, args)
	if src <= 0 then return print("Use /neverwanted in the game: it is for your own character.") end
	if not player(src) then return end
	if not is_admin(src) then return say(src, "Admin access required.") end
	local word = args[1] and string.lower(args[1])
	local want
	if word == nil then
		want = not never[src]
	elseif word == "on" or word == "off" then
		want = word == "on"
	else
		return say(src, "Usage: /neverwanted [on|off]")
	end
	set_never(src, want)
end, {restricted=true, help="Never wanted for yourself: /neverwanted [on|off]", usage="/neverwanted [on|off]",
	details={"no value: switches it on or off", "on or off: sets it"}, complete={{"on", "off"}}})

net.on("wanted:never_done", function(src, want, ok)
	if not player(src) or (want == true) ~= (never[src] == true) then return end
	if ok ~= true then
		never[src] = nil
		return say(src, "Your game can't do never wanted: update FasterMP.")
	end
	say(src, if want then "Never wanted is on: police leave you alone." else "Never wanted is off.", YELLOW)
end)

-- /kill: anyone kills their own character. Admins (and the console) may
-- name others: a name, #id, or @s (themselves), @a (everyone), @p (the
-- nearest other player), @r (anyone at random). Each game kills its own
-- character and says whether it could; chat says so once it did.
local KILL_WAIT = 5 -- seconds an answer to a kill is taken
local kills = {} -- target id -> {by = who asked, at = when}

-- A player by "#id", id, name or the start of a name.
local function find(who: string): (number?, string?)
	if who:match("^#%d+$") then
		local id = tonumber(who:sub(2))
		if id and player(id) then return id end
		return nil, "Nobody is #" .. who:sub(2) .. "."
	end
	local id = tonumber(who)
	if id and player(id) then return id end
	local low, exact, starts = who:lower(), {}, {}
	for _, p in players() do
		if p.name:lower() == low then
			table.insert(exact, p.id)
		elseif p.name:lower():sub(1, #low) == low then
			table.insert(starts, p.id)
		end
	end
	if #exact == 1 then
		return exact[1]
	elseif #exact == 0 and #starts == 1 then
		return starts[1]
	elseif #exact + #starts == 0 then
		return nil, "No player " .. who .. "."
	end
	return nil, who .. " could be several players: use their #id."
end

-- Who `/kill <who>` from `src` means: a list of ids, or nil and why.
local function targets(src: number, who: string): ({number}?, string?)
	local me = player(src)
	if who == "@s" then
		if not me then return nil, "@s is you: use it in the game." end
		return {src}
	elseif who == "@a" or who == "@r" then
		local all = {}
		for _, p in players() do table.insert(all, p.id) end
		if #all == 0 then return nil, "Nobody is here." end
		return if who == "@a" then all else {all[math.random(#all)]}
	elseif who == "@p" then
		if not me or not me.pos then return nil, "@p is the player nearest you: use it in the game." end
		local best, far = nil, math.huge
		for _, p in players() do
			if p.id ~= src and p.pos then
				local dx, dy, dz = p.pos.x - me.pos.x, p.pos.y - me.pos.y, p.pos.z - me.pos.z
				local d = dx * dx + dy * dy + dz * dz
				if d < far then best, far = p.id, d end
			end
		end
		if not best then return nil, "Nobody else is here." end
		return {best}
	end
	local id, why = find(who)
	if not id then return nil, why end
	return {id}
end

local function tell(src: number, text: string)
	if src == 0 then print(text) else say(src, text) end
end

register_command("kill", function(src, args)
	local who = args[1]
	if who == nil then
		if src <= 0 then return print("Use /kill <player|@a|@r> from the console.") end
		if not player(src) then return end
		kills[src] = {by = src, at = now()}
		return net.emit(src, "kill:do")
	end
	if not is_admin(src) then return say(src, "Admin access required to kill other players. /kill alone kills you.") end
	local ids, why = targets(src, who)
	if not ids then return tell(src, why) end
	for _, id in ids do
		kills[id] = {by = src, at = now()}
		net.emit(id, "kill:do")
	end
end, {help="Kills your character; admins: /kill <player|@s|@a|@p|@r>", usage="/kill [player|@s|@a|@p|@r]",
	-- Tab gives players' names and, after @, these (the chat box knows /kill).
	details={"no value: kills your own character", "player (admins): a name or #id", "@s: you, @a: everyone, @p: the nearest other player, @r: anyone at random (admins)"}})

-- A game's answer: whether it killed its character.
net.on("kill:done", function(src, ok, why)
	local k = kills[src]
	if not k then return end
	kills[src] = nil
	if now() - k.at > KILL_WAIT then return end
	local p = player(src)
	if not p then return end
	local by = k.by
	if ok == true then
		-- Only others killed by an admin are announced, to everyone.
		if by ~= src then net.emit(-1, "chat:add", {kind="system", text="An admin has killed " .. p.name .. " with magic.", color=YELLOW}) end
	elseif by == src then
		say(src, if why == "old" then "Your game can't do /kill: update FasterMP." else "You can't be killed in story mode or during a race.")
	else
		tell(by, if why == "old" then p.name .. "'s game can't do /kill." else p.name .. " can't be killed: they are in story mode or a race.")
	end
end)

on("player_left", function(p) gods[p.id], asked[p.id], kills[p.id] = nil, nil, nil end)

on("resource_stopping", function()
	for id in gods do net.emit(id, "god:set", false) end
	for id in never do net.emit(id, "wanted:never", false) end
end)
