--!strict
-- FiveM scripts can't change the game in FasterMP yet, but a server script can
-- send an event to the other resources on its server. This one does the work:
--
--   TriggerEvent('sixm_bridge:teleport', player, x, y, z)
--   TriggerEvent('sixm_bridge:car', player, '3d45e1e69ec09232')
--   AddEventHandler('sixm_bridge:car_made', function(player, car) end)
--   TriggerEvent('sixm_bridge:remove_car', car)
--
-- These are events within the server (`on`, not `net.on`): players can't
-- send them. Check who may have what in your own script before you ask.

local mine: { [number]: boolean } = {} -- the cars made here

on("sixm_bridge:teleport", function(player, x, y, z)
	if type(x) ~= "number" or type(y) ~= "number" or type(z) ~= "number" then
		return print("teleport: x, y and z are numbers")
	end
	net.emit(player, "sixm_bridge:teleport", x, y, z)
end)

on("sixm_bridge:car", function(player, model)
	local car = spawn_car(player, (tostring(model):gsub("^0x", "")))
	if car then
		mine[car] = true
	else
		print("no car for player " .. tostring(player) .. ": is the model a 64-bit hash in hex?")
	end
	emit("sixm_bridge:car_made", player, car)
end)

on("sixm_bridge:remove_car", function(car)
	if mine[car] then
		mine[car] = nil
		remove_object(car)
	end
end)

on("resource_stopping", function()
	for car in mine do
		remove_object(car)
	end
end)
