local opened = false
local function close()
    opened = false
    SendNUIMessage({ action = "close" })
    SetNuiFocus(false, false)
end

RegisterNUICallback("echo", function(data, cb)
    local value = type(data) == "table" and data.value or ""
    if type(value) ~= "string" or #value < 1 or #value > 96 then
        cb({ ok = false, error = "Enter 1–96 UTF-8 bytes." })
        return
    end
    cb({ ok = true, value = value })
end)

RegisterNUICallback("close", function(_, cb)
    cb({ ok = true })
    close()
end)

register_command("nuidemo", function()
    if opened then
        close()
        return
    end
    SetNuiFocusKeepInput(false)
    SetNuiFocus(true, true)
    opened = true
    SendNUIMessage({ action = "open", status = "Connected to the FasterMP resource." })
end, { help = "Open or close the FasterMP browser UI demo." })
