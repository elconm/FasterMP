# SXB1: bridge <-> PS5 LAN protocol (UDP, little-endian)

Every datagram: magic "SXB1" (4 bytes), type u8, then the body.
The bridge listens on UDP 30180. The PS5 sends from any port; the bridge
answers to the address of the last PS5 datagram.

## PS5 -> bridge
type 1 HELLO   : u32 ps5_ms   (sent once a second; keeps the link alive)
type 2 STATE   : STATE body (below), the local player's

## bridge -> PS5
type 3 STATUS  : u8 joined, u32 my_id, u32 server_rtt_us, u16 players, u8 name_len, name bytes (server status line, <=120)
type 4 PEER    : u32 id, u32 age_ms, u8 name_len, name[name_len], STATE body
type 5 LEFT    : u32 id

## STATE body (fixed 96 bytes)
u32 seq, u32 time_ms,
f32 pos[3], f32 heading_deg, f32 speed, f32 vel[3],
i16 health, u16 flags (larp_net::flags bits),
u64 weapon, u64 vehicle_model, u64 ped_model,
u32 seat_parent, f32 pitch, f32 roll, i8 seat (-128 on foot), u8 doors, u16 pad,
f32 aim[3]

## First contact
type 6 KNOCK (bridge -> PS5, no body): with `--ps5 IP`, the bridge sends this to
IP:30181 once a second. The PS5 listens on UDP 30181 and sends HELLO/STATE back
to the address the KNOCK came from (works when the PS5 can't start a
connection to the laptop, e.g. different subnets).

## M15: the server's scripts, keys, hits (types 7-11)

The bridge runs the server's client scripts (Luau, FasterMP's sandbox) for the PS5
player; what they show and ask comes to the PS5 as these. Strings are UTF-8.

### bridge -> PS5
type 7 PANEL  : u8 surface (0 left box, 1 top-right hud), u16 serial, u8 part, u8 parts,
                u8 columns, u8 first_row, u8 rows_here, then each row:
                u8 band (0 plain, 1 title, 2 selected, 3 rule, 4 head), u8 spans, each span:
                u8 column, u8 tone (0 text, 1 heading, 2 dim, 3 value, 4 good, 5 warn, 6 accent,
                7 red; 255 then u8 r, g, b), u8 len, text[len] (<= 120 bytes).
                A panel bigger than ~1100 bytes comes in parts with the same serial: draw it
                once all `parts` are in. parts = 0: hide the surface. Sent when it changes,
                and again every 2 s while shown.
type 8 NOTIFY : u16 ms, u8 len, text[len]   (a feed / ticker message)
type 9 CMD    : u8 kind, then
                1 SKIN     u64 model (0: back to your own ped)
                2 TELEPORT f32 x, y, z
                3 DAMAGE   u32 from (player id), i32 damage, u64 weapon, i32 bone (-1 unknown),
                           u8 kind (0 melee, 1 bullet, 2 vehicle, 3 push, 4 explosion, 5 other):
                           apply to your own character (APPLY_DAMAGE_TO_PED)
                4 CAPTURE  u8 on, u8 typing: while on, a script's box is open: keep the
                           controller from the game (resent every second while on)
                5 CAR      (M15b54) u32 id, u64 model, f32 x, y, z, heading, u8 auto_place: make the
                           vehicle the server made for our player (only with `--pnut cars`)
                6 UNCAR    (M15b54) u32 id: remove that vehicle again
                7 WORLD    (M15b54) u8 bits (1 ambient, 2 empty world), u8 hour, minute, second,
                           u32 ms per game minute, u32 weather, u8 traffic %, u8 people %
                           (255: the server doesn't set it); four times a second, `--pnut world`
                8 SWING    (M15b54) u32 from (player id), u32 target (0: none): play that player's
                           punch on their puppet (`--pnut swings`)
                With `--pnut hits`, 3 DAMAGE is 30 bytes in all: damage clamped to 1-1000, then
                three zero bytes.

### PS5 -> bridge
type 10 PAD   : u32 buttons held (PS layout: up 0x10, right 0x20, down 0x40, left 0x80,
                L1 0x400, R1 0x800, triangle 0x1000, circle 0x2000, cross 0x4000,
                square 0x8000). Send on every change, and ~5 times a second.
                Scripts see FasterMP's names: a = cross, b = circle, x = square, y = triangle,
                lb = L1, rb = R1; chat opens with L1+Right.
type 11 HIT   : u32 target player id, i32 damage (1-1000), u64 weapon, i32 bone,
                u8 kind (as above), f32 at[3]: our player took this health off that
                player's puppet; the bridge sends it to them as an impact.

type 12 TEXT  : (M15b) u8 flags (1 = typed and sent, 2 = cancelled), u8 len, text[len] (UTF-8,
                <= 200 bytes). Sent when the PS5 keyboard closes after a CAPTURE with typing = 1:
                the bridge types the text into the open box and presses Enter (flag 1), or
                presses Escape (flag 2).
type 13 MIC   : (Leonida Duo M15b5) u8 0, u16 320, 320 x i16: 20 ms of the PS5's mic, 16 kHz
                mono. Sent only while the last SPEAK had flag 1 (feature `voice-link`).
type 14 SPEAK : bridge -> PS5. u8 flags (1: push-to-talk held), u16 n, n x i16 at 16 kHz mono
                to play (n = 0: the flags alone, on a change and every half second).
                The flags come every half second while the PS5 is linked, with flag 0 while
                voice is off (not joined, no voice resource). The bridge also sends flag 0 when
                the PS5 goes quiet for 5 s and to an old address when a new session starts.
                The game should stop its mic when no SPEAK with flag 1 came for 1.5 s. Until a
                game side does, the bridge uses the PS5's mic only with `--ps5-voice`.

Deaths need no message: the STATE flag DEAD (128) going on makes the bridge
report the death (with whoever hit us in the last 10 s); going off, the respawn.

### The bridge on the PS5 itself (feature `ps5`)
The same bridge runs as a PS5 payload. A payload gets no command line: its arguments come
from the build (`build-bridge-ps5.sh <args...>`), then one per line from
`/data/sixm-bridge/args.txt` (`#` starts a comment). It works in `/data/sixm-bridge`
(key file, resources cache) and logs to `/data/sixm-bridge/bridge.log`. It listens on the
console's own LAN address, port 30180, and knocks on the loader's relay at that address,
port 30181 (the relay treats 127.0.0.1 as the game, so the packets never leave the console).

### The companion page
`http://<laptop>:30182/?t=<token>` (printed by the bridge at start; every request
needs the token): chat and /commands typed on a phone or the laptop, the server
browser (the public list, or `--list URL`), what the TV shows, the scripts' log.

## M15b56: outfits and the ported extras (types 15-16)
Leonida Duo M15b54 or newer reads these; older game sides ignore the types.

type 15 LOOK  : bridge -> PS5. u32 id, u64 model, u32 preset (0: none), u8 n (<= 40),
                n x (u32 item, u32 variant; 0: the item's base). What player `id` wears, from
                FasterMP's looks; sent when it changes and again every 5 s.
type 16 SWING : PS5 -> bridge. u32 target player id (0: none). Our player swung a fist; read only
                with `--pnut swings`, at most one in 400 ms, and sent to the server as Melee.

The `--pnut` words (`hits world cars swings punch gate mode summon`, or `all`) are all off by default.
Server effects (skin, teleport, notices, menus) first pass the player's `caps.txt` in the bridge's
folder: `<server | *> cap -cap all -all` per line, read in order on top of the defaults (on: fx.teleport,
fx.skin, fx.map, fx.marker, fx.notice, ui.menu; off: fx.car, fx.weapon), again on every join.

## M15c: no new messages
Everything in M15c is the bridge's: the PS5 side (Leonida Duo M15b) is unchanged and speaks the same SXB1.
- The PS5's PAD (type 10) is now read through FasterMP's actions (`input.action_*`, FasterMP `keys.rs`): every action
  has a controller combo on the PS5 (the table in `src/host.rs`, `ACTIONS`). L1 or R1 alone is a tap.
- The server browser, the player list and the voice range map are PANELs (type 7) the bridge makes itself.
- Hot mic on/off is said with a NOTIFY (type 8).
- The chat feed (new chat lines also as NOTIFY) is off by default since the PS5 draws the chat box (M15b);
  `--feed` turns it back on (for a PS5 side that can't draw panels, like M15a2).
