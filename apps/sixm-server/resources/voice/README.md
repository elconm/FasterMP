# FasterMP Voice

A native FasterMP port of pma-voice's optional-resource model, not a drop-in
FiveM script or a TeamSpeak plugin. No extra client install or voice port.

- On a new server, init installs voice alongside the other default resources.
- On an existing server, upgrade the server executable and copy this folder
  to the server's configured resources directory. Do not overwrite a custom policy.
- In the server console: start voice, stop voice, or restart voice.
- Set autostart = false in resource.toml to leave voice off at boot.
- Players hold N to talk (or the key they choose in Settings), use /voice for settings and
  /voicerange whisper, /voicerange normal, or /voicerange shout.
- Hot mic is off by default. Enable it in Voice chat settings, bind Hot mic on / off,
  or use `voice hotmic on` in F9 (use `off` to stop, or omit to toggle).
  HOT MIC means listening; SENDING means speech is going out. Menus do not mute it.
  Switching windows or losing the indicator closes automatic capture. Holding
  talk sends even quiet sounds. Speech detection can mistake background sounds for speech.
- The default ranges are 8, 30 and 60 metres. Edit the [voice] table and
  restart the resource to configure them. Each new session starts in normal mode.

Players mute someone with the microphone next to their name in the player list
(needs the `roster` resource), or with `voice mute <id>` in F9. It is theirs
alone: the one muted is not told, and it ends with the session.

The server owns range, same-zone routing, rate limits, and switching the
relay on and off. FasterMP's native backend owns capture, playback, and player
preferences; Luau has no raw audio access and no way to re-enable a muted
microphone. Nothing records audio. Clients older than 129 that already
support FasterMP voice keep normal push-to-talk on upgraded servers. Build 129+
does not open audio on a server that does not advertise this resource.

This first port implements proximity modes, voice channels and a radio key; it does not
yet implement pma-voice's calls or its FiveM scripting API. Build 130 uses wideband Opus in the same bounded datagram as the legacy
fallback. Only clients that advertise the decoder receive the enhancement;
older players can still use the previous 8 kHz audio. The server splits each
frame: a game that agreed to compact voice gets only the Opus part (about 60
bytes instead of 220), an older wideband game the whole frame, and a game
without the decoder only the 8 kHz part. Games keep sending the whole frame.
`compact_voice = false` in server.toml (or `--no-compact-voice`) sends every
wideband game the whole frame, as servers did before.

## Channels

Another server resource (a radio, a phone) puts a player on a channel, a whole
number, with `emit("voice:join", id, channel)` and takes them off with
`emit("voice:leave", id, channel)`. A player's own client cannot send these.
Within the voice resource they are `voice.join` and `voice.leave`.

A third word says how the player is on the channel:
`emit("voice:join", id, channel, how)`, with `how` one of

- `"talk"` (the default): whatever they say reaches the channel. An open line.
- `"phone"`: as `"talk"`, and the channel hears them as over a phone (see
  "Radio and phone sound" below). For a phone call.
- `"radio"`: the channel hears them only while they hold their Radio key.
- `"radio2"`: the channel hears them only while they hold their second Radio key
  (Radio 2). For a player who talks on two nets with a key each.
- `"listen"`: the channel never hears them. A scanner.

Every word hears the whole channel. Joining a channel again with another word
changes it, and a word that is not one of these joins no one. A player binds
the Radio and Radio 2 keys in Settings, under Controls; they have no key until
they do, and take the same hold keys and mouse buttons as the talk key. Neither
shares a key with the talk key or with each other.

- Everyone on the channel hears everyone else on it in the same zone, at any
  distance, whatever range mode the talker is in. The client does not lower
  the volume with distance, so a far member is heard at normal level.
- A listener still hears at most 8 talkers at once, the nearest. A talker on a
  channel counts at their real distance, so a busy channel does not push out
  people standing next to you, and people next to you can crowd out a far
  channel member.
- Someone in range who is also on the channel hears each frame once.
- A channel does not cross zones, and a player is on at most 8 channels.
- Anyone whose position the server does not know yet neither reaches nor
  hears anyone, channel or not.
- The Radio key opens the microphone only while it is held, and only for a
  player on a `"radio"` channel; no script, event or setting can open it. While it
  is held the frame also reaches the player's `"talk"` and `"radio"` channels. The
  Radio 2 key is the same for `"radio2"` channels: only while it is held, only for
  a player on a `"radio2"` channel, reaching their `"talk"` and `"radio2"` channels
  and never a `"radio"` one. The talk key alone reaches `"talk"` channels only.
  People near you hear you either way, as in a room: use a short range if you do
  not want that.
- If both radio keys are held at once, the first Radio key is the one that
  talks (while it has a `"radio"` channel to talk on): a frame goes with one key,
  never both.
- A player on a `"radio"` or `"radio2"` channel is told so with the client event
  `sixm:voice:radio`, with a boolean for each key, and only then does that key do
  anything. Calling `voice.join` often is safe: a repeat changes nothing, and the
  player is told at most twice a second.
- Radio needs a client and a server that both offer it (`world.rs`, `RADIO_VOICE`),
  and Radio 2 the same with `RADIO2_VOICE`. An older client on a `"radio"` channel
  hears it but cannot talk to it: its talk key reaches only the people near it. A
  client from before the second key reads only the first boolean, and on a
  `"radio2"` channel hears it but cannot talk to it in the same way. On an older
  server the Radio keys do nothing.
- Your resource decides who may join.
- Channels end when the voice resource stops or restarts, and when the player leaves.
  A resource that stops does not take its players off their channels.

### One Radio key, several radios

There is one Radio key, but it does not mean one radio. The key reaches only the
channels the player is on by the word `"radio"`, so a resource that wants a police
net and an EMS net keeps the player on the one they have chosen as `"radio"` and
on the rest as `"listen"`: the chosen channel radio, the rest listen.

```lua
-- the officer picks the police net (channel 1); they still hear EMS (channel 2)
emit("voice:join", id, 1, "radio")
emit("voice:join", id, 2, "listen")
-- later they switch to EMS: join again with the other words
emit("voice:join", id, 1, "listen")
emit("voice:join", id, 2, "radio")
```

While they hold the key only the `"radio"` channel hears them. The `"listen"`
channel never does, but the player still hears it. Without the key neither channel
hears them. Every channel they are on by `"talk"` hears them whether or not the key
is held, so use `"talk"` only for a channel that should always hear them (a phone
call; `"phone"` does the same with the phone's sound). Which channel is chosen, and who
may change it, is the resource's rule: FasterMP keeps no "current radio".

### Two Radio keys, two radios at once

A player who should answer two nets without a step in between puts one on
`"radio"` and the other on `"radio2"`. The Radio key then talks on the first and
the Radio 2 key on the second, and they hear both.

```lua
-- a crew net (channel 1) on the first key, a site-wide net (channel 2) on the second
emit("voice:join", id, 1, "radio")
emit("voice:join", id, 2, "radio2")
```

There are two keys, not more: a third net is one of the two keys plus switching,
as above. A script can read which key is talking with `voice.radio_held()`, see
`docs/modding/reference.md`.

### Radio and phone sound

A voice heard over a channel can sound like it came through a radio or a phone. The
listener's game makes the sound from the frames it already gets; nothing more is sent
and the talker's game does nothing different.

- A frame that reaches a listener over a `"radio"` or `"radio2"` channel (the talker
  holding that key) sounds like a radio: a narrow band, a little distortion and light
  static under the voice.
- A frame that reaches a listener over a channel the talker is on by `"phone"` sounds
  like a phone call: the narrow band of a phone line.
- Everything else, the people near you and `"talk"` channels, stays as it was.
- If one frame reaches a listener over both, the radio wins. As in pma-voice, a
  member standing next to you still sounds like the channel: each frame is heard once.
- It is on by default. A player turns it off in Settings, Voice chat, **Radio and
  phone sound**, and then hears every voice plain.
- It needs a client and a server that both offer it (`world.rs`, `VOICE_EFFECTS`).
  An older client hears the same frames plain. On an older server `"phone"` is not a
  word, so `voice.join` returns false: a resource that wants to work on both can
  try `"phone"` and fall back to `"talk"`:

```lua
if not voice.join(id, call, "phone") then voice.join(id, call, "talk") end
```

There is no click when a radio key is pressed or let go.

Reference: https://github.com/AvarianKnight/pma-voice
