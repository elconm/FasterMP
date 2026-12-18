-- This resource can open the settings, but cannot read the mic or override
-- the player's persistent preferences. Recorder and push-to-talk are native.
on("resource_started", function()
    if voice ~= nil and voice.wideband ~= nil then voice.wideband() end
end)
register_command("voice", function()
    if voice ~= nil and voice.settings ~= nil then voice.settings() end
end, {help = "open FasterMP voice settings; your talk key is N unless you change it", usage = "/voice",
    details = {"no values: opens the voice settings; /voicerange sets how far you carry"}})
