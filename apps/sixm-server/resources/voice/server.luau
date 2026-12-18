-- Server-owned proximity policy; distances live in the manifest.
-- Other resources put a player on a channel with emit("voice:join", id, channel)
-- and take them off with emit("voice:leave", id, channel). `on` hears only the
-- server's own scripts, never a player's client. A third word says how they
-- are on it: "talk" (the default), "radio", "radio2", "listen" or "phone".
on("voice:join", function(id, channel, how) voice.join(id, channel, how) end)
on("voice:leave", function(id, channel) voice.leave(id, channel) end)
local modes = {whisper = 0, normal = 1, shout = 2}
register_command("voicerange", function(src, args)
    if src == 0 then return end
    local label = string.lower(args[1] or "")
    local mode = modes[label]
    if mode == nil then
        notice(src, "Usage: /voicerange whisper | normal | shout")
        return
    end
    local metres = voice.set_mode(src, mode)
    if metres ~= nil then
        notice(src, string.format("Voice range: %s (%g m). Hold your talk key to speak.", label, metres))
    end
end, {help = "proximity voice distance: /voicerange whisper | normal | shout", usage = "/voicerange <whisper | normal | shout>",
    details = {"whisper, normal, shout: how far your voice carries"}, complete = {{"whisper", "normal", "shout"}}})
