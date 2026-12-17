on("resource_started", function()
    if type(ui.page) == "function" then net.emit("car-tools:page") end
end)
net.on("car-tools:page", function(access)
    if type(ui.page) ~= "function" then return end
    local admin = access ~= "all"
    ui.page({title="Car", rows={
        {id="fix", label="Fix", admin=admin},
        {id="flip", label="Flip", admin=admin},
    }})
end)
on("menu_select", function(id)
    if id == "fix" then execute("fix") elseif id == "flip" then execute("flip") end
end)
net.on("car-tools:use", function(action)
    if type(car_tool) ~= "function" then return ui.notify("Update FasterMP to use car tools.") end
    car_tool(action)
end)
