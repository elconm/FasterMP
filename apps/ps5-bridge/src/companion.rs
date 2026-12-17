// SPDX-License-Identifier: GPL-3.0-or-later
//! The companion page: a small web page the bridge serves on the LAN, for a
//! phone or the laptop next to the TV. The PS5 player gets a keyboard for
//! the chat box and commands, the server browser, and the scripts' log.
//!
//! Only plain std: one thread answers HTTP/1.0 requests; the page asks for
//! `/state` (JSON) a few times a second and posts what is typed. Every
//! request must carry the session's token (`?t=...`, 16 random bytes, printed
//! at start), so no one else on the network can type as the player; without
//! a random source the page doesn't start. Requests are capped in size.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the page sent.
#[derive(Debug, Clone)]
pub enum Input {
    /// Text for the box that has the typing (chat).
    Type(String),
    /// A named key (`enter`, `escape`, `t`, `slash`, `up`, `down`...).
    Key(String),
    /// A command line, as `/name args` in chat.
    Command(String),
    /// Join this server (`host:port`, and its fingerprint from the list).
    Join(String, Option<String>),
    /// Fetch the public server list again.
    Browse,
    /// Push-to-talk held (true, sent again while held) or let go.
    Talk(bool),
}

/// The page's push-to-talk: held only while the page keeps saying so. The
/// page sends "held" every [`TALK_RENEW`]; a page that closes, sleeps or loses
/// the network stops, and the hold runs out by itself after [`TALK_LEASE`],
/// so the microphone never stays open on a let-go that never arrived.
pub const TALK_LEASE: Duration = Duration::from_millis(500);
pub const TALK_RENEW: Duration = Duration::from_millis(150);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TalkLease(Option<Instant>);

impl TalkLease {
    /// The page said held (`true`) or let go.
    pub fn said(&mut self, held: bool, now: Instant) {
        self.0 = held.then_some(now + TALK_LEASE);
    }
    /// Let go now (another server, or the page gone).
    pub fn clear(&mut self) {
        self.0 = None;
    }
    pub fn held(&self, now: Instant) -> bool {
        self.0.is_some_and(|until| now < until)
    }
}

#[derive(Default)]
pub struct Page {
    /// The newest state as JSON (the bridge writes it each tick it changes).
    pub state: String,
    pub inbox: Vec<Input>,
}

pub type Shared = Arc<Mutex<Page>>;

/// The most a request's line and headers may take (bytes), and how many
/// header lines: past either the connection is dropped, before the token is
/// even looked at, so nobody on the network can fill the bridge's memory.
const HEAD_MOST: u64 = 8 * 1024;
const HEADERS_MOST: usize = 32;
/// The most a posted body may be.
const BODY_MOST: usize = 4096;

/// 16 random bytes as hex, or None: no randomness, no page (never a guessable token).
fn token() -> Option<String> {
    let mut b = [0u8; 16];
    let mut got = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_ok();
    // the PS5 may have no /dev/urandom: its getrandom then (ps5-std-rt provides it)
    #[cfg(target_os = "freebsd")]
    if !got {
        // SAFETY: fills the 16-byte buffer; says how many bytes it wrote.
        got = unsafe { libc::getrandom(b.as_mut_ptr().cast(), b.len(), 0) } == b.len() as isize;
    }
    (got && b != [0u8; 16]).then(|| b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Equal, in a time that doesn't say how much of it matched.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Starts the page on `addr`; returns its shared state and the token.
pub fn start(addr: &str) -> std::io::Result<(Shared, String)> {
    let tok = token().ok_or_else(|| std::io::Error::other("no random source for the page's token: the page stays off"))?;
    let listener = TcpListener::bind(addr)?;
    let shared: Shared = Arc::default();
    let (s, t) = (shared.clone(), tok.clone());
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let _ = conn.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = serve(conn, &s, &t);
        }
    });
    Ok((shared, tok))
}

fn query<'a>(path: &'a str, key: &str) -> Option<&'a str> {
    path.split_once('?')?.1.split('&').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

fn reply(mut c: TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(c, "HTTP/1.0 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n", body.len())?;
    c.write_all(body)
}

fn serve(c: TcpStream, page: &Shared, tok: &str) -> std::io::Result<()> {
    let too_big = || std::io::Error::new(std::io::ErrorKind::InvalidData, "request too big");
    let mut r = BufReader::new(c.try_clone()?.take(HEAD_MOST + BODY_MOST as u64));
    let mut head = 0u64;
    let mut line = |r: &mut BufReader<_>, s: &mut String| -> std::io::Result<usize> {
        let n = r.read_line(s)?;
        head += n as u64;
        if head > HEAD_MOST || (n > 0 && !s.ends_with('\n')) { return Err(too_big()); }
        Ok(n)
    };
    let mut first = String::new();
    line(&mut r, &mut first)?;
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/").to_string());
    let mut len = 0usize;
    for headers in 0.. {
        if headers > HEADERS_MOST { return Err(too_big()); }
        let mut h = String::new();
        if line(&mut r, &mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0).min(BODY_MOST);
        }
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    let body = String::from_utf8_lossy(&body).to_string();
    if !query(&path, "t").is_some_and(|t| same(t, tok)) {
        return reply(c, "403 Forbidden", "text/plain", b"open the address the bridge printed (with ?t=...)");
    }
    let route = path.split('?').next().unwrap_or("/");
    match (method, route) {
        ("GET", "/") => reply(c, "200 OK", "text/html; charset=utf-8", PAGE.replace("__TOKEN__", tok).as_bytes()),
        ("GET", "/state") => {
            let s = page.lock().map(|p| p.state.clone()).unwrap_or_default();
            reply(c, "200 OK", "application/json", s.as_bytes())
        }
        ("POST", r) => {
            let input = match r {
                "/type" => Some(Input::Type(body.chars().take(400).collect())),
                "/key" => Some(Input::Key(body.trim().chars().take(20).collect())),
                "/command" => Some(Input::Command(body.chars().take(400).collect())),
                "/join" => {
                    let mut it = body.trim().splitn(2, ' ');
                    let addr = it.next().unwrap_or("").to_string();
                    let fp = it.next().map(str::to_string).filter(|f| !f.is_empty());
                    (!addr.is_empty()).then_some(Input::Join(addr, fp))
                }
                "/browse" => Some(Input::Browse),
                "/talk" => Some(Input::Talk(body.trim() == "1")),
                _ => None,
            };
            match input {
                Some(i) => {
                    if let Ok(mut p) = page.lock() {
                        if p.inbox.len() < 64 {
                            p.inbox.push(i);
                        }
                    }
                    reply(c, "200 OK", "text/plain", b"ok")
                }
                None => reply(c, "404 Not Found", "text/plain", b"no"),
            }
        }
        _ => reply(c, "404 Not Found", "text/plain", b"no"),
    }
}

const PAGE: &str = r##"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>FasterMP PS5 companion</title>
<style>
body{font:15px system-ui,sans-serif;background:#111;color:#ddd;margin:0;padding:10px}
h2{font-size:14px;margin:14px 0 6px;color:#9cf;text-transform:uppercase;letter-spacing:.05em}
.panel{background:#000a;border:1px solid #333;padding:6px;font-family:ui-monospace,monospace;white-space:pre;overflow-x:auto;min-height:1em}
.row.title{color:#fc6;font-weight:bold}.row.selected{background:#246}.row.head{color:#9cf}.row.rule{border-top:1px solid #444;height:0}
input,button{font:inherit;padding:8px;border-radius:6px;border:1px solid #444;background:#222;color:#eee}
#line{width:calc(100% - 110px)} button{cursor:pointer}
.servers div{padding:6px;border-bottom:1px solid #222;cursor:pointer}.servers div:hover{background:#223}
#status{color:#8c8}.dim{color:#888}.log{font-family:ui-monospace,monospace;font-size:12px;max-height:200px;overflow:auto;white-space:pre-wrap}
#talk{width:100%;padding:16px;margin-top:6px}#talk.on{background:#a22}
</style></head><body>
<div id="status">connecting...</div>
<h2>Chat</h2>
<form id="f"><input id="line" autocomplete="off" placeholder="say something, or /command"><button>Send</button></form>
<button id="talk">Hold to talk</button>
<h2>On the TV</h2>
<div class="panel" id="p0"></div><div class="panel" id="p1" style="margin-top:6px"></div>
<h2>Notices</h2><div class="log" id="notes"></div>
<h2>Servers <button id="browse">refresh</button></h2>
<div class="servers" id="servers"><span class="dim">press refresh</span></div>
<h2>Join by address</h2><form id="j"><input id="addr" placeholder="ip:port"><button>Join</button></form>
<h2>Scripts</h2><div class="log" id="log"></div>
<script>
const T="__TOKEN__",q=p=>p+"?t="+T;
const post=(p,b)=>fetch(q(p),{method:"POST",body:b});
const esc=s=>String(s).replace(/[&<>]/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;"}[c]));
const TONES=["#ddd","#9cf","#888","#fff","#8c8","#fc6","#f9c","#f55"];
function color(t){return t&&t.rgb?`rgb(${t.rgb.join(",")})`:TONES[(t&&t.n)||0]}
function panel(el,p){if(!p){el.innerHTML='<span class="dim">(nothing)</span>';return}
 el.innerHTML=p.rows.map(r=>{let line=[],html="";for(const s of r.spans){html+=`<span style="color:${color(s.tone)}">${" ".repeat(Math.max(0,s.col-line.length))}${esc(s.text)}</span>`;line=line.concat(" ".repeat(Math.max(0,s.col-line.length)).split(""),s.text.split(""))}
 return `<div class="row ${r.band}">${html||"&nbsp;"}</div>`}).join("")}
let lastServers="";
async function tick(){try{const s=await (await fetch(q("/state"))).json();
 document.getElementById("status").textContent=s.status;
 panel(document.getElementById("p0"),s.panels[0]);panel(document.getElementById("p1"),s.panels[1]);
 document.getElementById("notes").textContent=s.notices.join("\n");
 const lg=document.getElementById("log");lg.textContent=s.log.join("\n");
 const sv=JSON.stringify(s.servers);if(sv!==lastServers){lastServers=sv;const el=document.getElementById("servers");
  el.innerHTML=s.servers.length?"":'<span class="dim">'+esc(s.servers_note||"none")+'</span>';
  for(const x of s.servers){const d=document.createElement("div");d.innerHTML=`<b>${esc(x.name)}</b> <span class="dim">${x.players}/${x.max} &middot; ${esc(x.join)}</span><br><span class="dim">${esc(x.description)}</span>`;
   d.onclick=()=>{if(confirm("Join "+x.name+"?"))post("/join",x.join+" "+x.fingerprint)};el.appendChild(d)}}
}catch(e){document.getElementById("status").textContent="bridge not answering"}}
setInterval(tick,300);tick();
document.getElementById("f").onsubmit=e=>{e.preventDefault();const l=document.getElementById("line");if(l.value){post("/command",l.value)};l.value=""};
document.getElementById("j").onsubmit=e=>{e.preventDefault();post("/join",document.getElementById("addr").value)};
document.getElementById("browse").onclick=()=>post("/browse","");
const tb=document.getElementById("talk");let renew=null;const talk=on=>{tb.classList.toggle("on",on);post("/talk",on?"1":"0");clearInterval(renew);renew=on?setInterval(()=>post("/talk","1"),150):null};
for(const ev of ["pagehide","blur"])addEventListener(ev,()=>{if(tb.classList.contains("on"))talk(false)});document.addEventListener("visibilitychange",()=>{if(document.hidden&&tb.classList.contains("on"))talk(false)});
for(const [a,b] of [["pointerdown",1],["pointerup",0],["pointerleave",0]])tb.addEventListener(a,e=>{e.preventDefault();if(b||tb.classList.contains("on"))talk(!!b)});
</script></body></html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_runs_out_when_the_page_stops_renewing_it() {
        let t = Instant::now();
        let mut l = TalkLease::default();
        assert!(!l.held(t));
        l.said(true, t);
        assert!(l.held(t + TALK_RENEW));
        // Renewed: still held past the first lease.
        l.said(true, t + TALK_RENEW * 3);
        assert!(l.held(t + TALK_LEASE + TALK_RENEW));
        // The page closed without letting go: it runs out by itself.
        assert!(!l.held(t + TALK_RENEW * 3 + TALK_LEASE));
        // A let-go, and another server, end it at once.
        l.said(true, t);
        l.said(false, t);
        assert!(!l.held(t));
        l.said(true, t);
        l.clear();
        assert!(!l.held(t));
    }

    #[test]
    fn the_token_is_long_random_and_compared_whole() {
        let (a, b) = (token().expect("random"), token().expect("random"));
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        assert!(same(&a, &a.clone()));
        assert!(!same(&a, &b) && !same(&a, &a[..31]) && !same(&a, ""));
    }
}
