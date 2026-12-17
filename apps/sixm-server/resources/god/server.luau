-- God mode for admins: their own character can't be hurt. The server
-- decides who has it; the game only does what it is told, and says
-- whether it could.
local gods, asked, serial = {}, {}, 0

local function say(id, text)
	net.emit(id, "chat:add", {kind="system", text=text})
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
			say(src, "God mode " .. (if want then "on" else "off") .. " was requested, but your game hasn't confirmed it yet.")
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
	say(src, if want then "God mode is on: you can't be hurt." else "God mode is off.")
end)

-- The game started its side again (a restart there): it is told again.
net.on("god:hello", function(src)
	if gods[src] and player(src) and is_admin(src) then net.emit(src, "god:set", true) end
end)

-- An admin no longer: it goes.
set_interval(1000, function()
	for id in gods do
		if not player(id) then
			gods[id], asked[id] = nil, nil
		elseif not is_admin(id) then
			set(id, false)
			asked[id] = nil
			say(id, "God mode is off: you are not an admin now.")
		end
	end
end)

on("player_left", function(p) gods[p.id], asked[p.id] = nil, nil end)

on("resource_stopping", function()
	for id in gods do net.emit(id, "god:set", false) end
end)
