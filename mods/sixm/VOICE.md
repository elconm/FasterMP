# Proximity voice: design (step 1 of 5 built: the relay)

Players hear the players near them, louder the closer they are, from the
side they stand on. A resource can change who hears whom (radios, phone
calls, a whole-server channel), as FiveM's voice resources do on top of its
voice server.

## What the game gives us: nothing

The title has no voice path we can use (checked in the exe):
- its audio goes out through the console's sound chip (AcpHal, xapu) only;
  it imports no microphone capture (no WASAPI capture, XAudio2 capture or
  device enumeration);
- the console's chat library (GameChat2) isn't shipped;
- none of the 37 network natives it registers is about talking; the only
  native with "voice" in its name sets an NPC's speech volume;
- strings such as "AllowIngameVoiceCommunications" are privacy settings and
  telemetry names, with no code behind them we can drive.

So all of it is ours, and it runs beside the title, not through it: the FasterMP
mod is a PC DLL and can open the PC's microphone and speakers itself.

## The path of a word

```
mic -> WASAPI capture (48 kHz mono, 20 ms frames)
    -> push-to-talk / voice activation gate
    -> Opus encode (VOIP mode, ~24 kbit/s, in-band FEC)
    -> QUIC datagram  Voice { seq, frame }            (unreliable, ~70 bytes)
    -> sixm-server: who hears this? (distance, or a resource's routing)
    -> QUIC datagram  Voice { from, seq, frame } to each listener
    -> per-talker jitter buffer (40-100 ms, adapts) -> Opus decode (PLC on loss)
    -> gain by distance, pan by the camera's heading
    -> mix -> WASAPI render (shared mode, the default output device)
```

### Capture and sending (FasterMP mod)
- WASAPI shared-mode capture on its own thread, the default communications
  device; resampled to 48 kHz mono if the device runs otherwise.
- **Push-to-talk by default** (key `N`, rebindable); voice activation as an
  option (an energy gate with a short hold). Nothing is captured or sent
  until the player turns voice on: the mic is opened only then.
- Opus through libopus (`audiopus`/`opus` crate, built statically). 20 ms
  frames, 24 kbit/s, FEC on, DTX on (silence costs nothing).
- Sent as a new `Datagram::Voice` beside the state datagrams larp-net already
  sends. A lost frame isn't resent: Opus hides it.

### The server (larp-net + a resource)
- The server **relays**, it doesn't mix: each listener gets each talker's own
  stream, so its game can place it in space. It never decodes audio.
- Who hears a frame is decided per talker, refreshed with the positions it
  already has (not per frame):
  - default: everyone within `range` metres (default 30) of the talker;
  - at most 8 talkers per listener (the nearest), to bound bandwidth;
  - built: `voice.join` / `voice.leave` channels (a member hears the others in
    their zone at any distance; the nearest-8 limit still applies), as `"talk"`,
    `"radio"` (the channel hears the member only while the Radio key is held:
    its frames go under their own datagram tag, switched on by a capability bit
    both sides offer), `"radio2"` (the same for the second Radio key, under a
    second tag and bit of its own), `"listen"` or `"phone"` (as `"talk"`);
  - built: a listener whose game offers `VOICE_EFFECTS` gets each frame that
    reached it over a radio or a `"phone"` channel under a tag of its own with
    the effect, and plays it with a radio's or a phone's sound
    (`mods/sixm/src/voice_fx.rs`, after the per-talker level; off in Settings);
  - a resource can override it, like FiveM's voice resources:
    - `voice.set_range(id, metres)` (whisper, normal, shout);
    - `voice.set_targets(id, {ids...} | nil)` for radios and calls: those
      players hear the talker at full volume, without positioning;
    - `voice.talking(id)` and the events `voice_start(id)` / `voice_stop(id)`.
- The same per-player rate limit idea as events: more than ~60 frames a second
  from one player is dropped.
- Cost: ~70 bytes × 50 frames/s ≈ 28 kbit/s per talker per listener. Eight
  talking at once near one listener ≈ 225 kbit/s down. Fine for a home server.

### Playback (FasterMP mod)
- One jitter buffer and Opus decoder per talker. A talker silent for 1 s has
  its decoder dropped.
- Volume: full within 3 m, falling to nothing at the talker's range (an
  inverse-distance curve, clamped). Pan: the angle between the camera's
  heading and the talker, constant-power stereo. Positions come from the
  puppets the mod already tracks, so they are as fresh as what the player
  sees.
- Mixed with a soft limiter and played through WASAPI on the default output
  device, its own stream: the title's sound is untouched.
- A per-player mute and volume (from the F9 console and a resource API), and a
  master voice volume.

### Showing it
- A small HUD list of who is talking (the nearest few), and a marker over a
  talking puppet's head once 3D text over peds is in.
- Client scripts get `voice.talking(id)` and `voice_start` / `voice_stop`, so a
  resource can draw its own.
- Built: every client script gets `voice.radio_held()`: true while this player's
  frames go out as radio (either Radio key held, armed by the server, voice on, no
  menu over it), and then a second value, `"radio"` or `"radio2"`, for which key.
  A read only; it cannot open the microphone. With both keys held the first one
  talks: a frame goes out with one key.

## Privacy
- Off until the player turns it on; the mic opens only then.
- The server sees every frame it relays (it must route them) but doesn't keep
  them. The server owner could record; players should know that, as on any
  voice server. The F9 console says so when voice is turned on.

## Order of work
1. **Done** (a datagram of its own, `encode_voice`; 30 m, 8 talkers, 60 frames/s).
   `Datagram::Voice` in larp-net, relayed by range in the server; headless
   tests with Opus frames between clients (who hears whom, limits).
2. A `sixm-server bot --voice <wav>` that talks from a file: a speaker to test
   with, alone.
3. Playback in the mod (decode, gain, pan, WASAPI render), tested against the
   bot in game.
4. Capture and push-to-talk in the mod.
5. The resource API (`voice.*`) and a `voice` resource with whisper/shout
   ranges and radio channels, like the chat.
