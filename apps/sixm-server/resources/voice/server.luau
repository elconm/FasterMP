-- Server-owned proximity policy; distances live in the manifest.
-- Other resources put a player on a channel with emit("voice:join", id, channel)
-- and take them off with emit("voice:leave", id, channel). `on` hears only the
-- server's own scripts, never a player's client. A third word says how they
-- are on it: "talk" (the default), "radio", "radio2" or "listen".
on("voice:join", function(id, channel, how) voice.join(id, channel, how) end)
on("voice:leave", function(id, channel) voice.leave(id, channel) end)
local modes = {whisper = 0, normal = 1, shout = 2}
local labels = {[0] = "whisper", [1] = "normal", [2] = "shout"}
-- The mode each player chose this session; a new session starts in normal.
local chosen: {[number]: number} = {}
-- When each player last asked for their range, for the range map.
local asked: {[number]: number} = {}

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
        chosen[src] = mode
        net.emit(src, "voice:range", label, metres)
        notice(src, string.format("Voice range: %s (%g m). Hold your talk key to speak.", label, metres))
    end
end, {help = "proximity voice distance: /voicerange whisper | normal | shout", usage = "/voicerange <whisper | normal | shout>",
    details = {"whisper, normal, shout: how far your voice carries"}, complete = {{"whisper", "normal", "shout"}}})

-- The range map asks for its circle: the player's own mode again, which
-- changes nothing, answers with its distance. At most once a second.
net.on("voice:ask", function(src)
    if asked[src] ~= nil and now() - asked[src] < 1 then return end
    asked[src] = now()
    local mode = chosen[src] or modes.normal
    local metres = voice.set_mode(src, mode)
    if metres ~= nil then net.emit(src, "voice:range", labels[mode], metres) end
end)

on("player_left", function(p)
    chosen[p.id], asked[p.id] = nil, nil
end)
