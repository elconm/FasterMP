-- Does what the server's god script says, and answers once the game has
-- done it (a game too old for god mode has no `god`, and says so).
local waiting
net.on("god:set", function(want)
	local on = want == true
	if type(god) ~= "function" or type(god_state) ~= "function" then
		waiting = nil
		return net.emit("god:done", on, false)
	end
	god(on)
	waiting = on
end)
on("tick", function()
	if waiting ~= nil and god_state() == waiting then
		net.emit("god:done", waiting, true)
		waiting = nil
	end
end)
on("resource_started", function() net.emit("god:hello") end)

-- /clearwanted: the game clears our stars on its next tick.
net.on("wanted:clear", function()
	if type(clear_wanted) ~= "function" then
		return net.emit("wanted:cleared", false, "old")
	end
	net.emit("wanted:cleared", clear_wanted() == true)
end)

-- /neverwanted: held by the game in free roam until it is told off.
net.on("wanted:never", function(want)
	local on = want == true
	if type(never_wanted) ~= "function" then
		return net.emit("wanted:never_done", on, false)
	end
	net.emit("wanted:never_done", on, never_wanted(on) == true)
end)

-- /kill: our own character, as health.set(0) does; the answer says whether it could.
net.on("kill:do", function()
	if type(health) ~= "table" or type(health.set) ~= "function" then
		return net.emit("kill:done", false, "old")
	end
	local ok, left = pcall(health.set, 0)
	net.emit("kill:done", ok and left == 0)
end)
