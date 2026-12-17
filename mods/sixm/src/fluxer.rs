//! Signing in with Fluxer from the server browser (`larp_net::fluxer` has
//! how it works end to end).
//!
//! "Sign in with Fluxer" opens the player's browser at Fluxer, and a small
//! listener on this PC ([`larp_net::fluxer::CALLBACK_PORTS`]) takes the code
//! Fluxer sends back. The server list finishes the sign-in and answers with
//! a pass: kept in `fluxer.json` in the data folder and shared only on disclosed,
//! required joins until it expires (30 days). Nothing of Fluxer's own (no token) is
//! ever on this PC.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use larp_mod_api::Mod;
use larp_net::fluxer::{self as fx, Grant, Pass, PassData};

/// Where the pass is kept.
const FILE: &str = "fluxer.json";
/// How long the browser has to come back.
const WAIT: Duration = Duration::from_secs(5 * 60);
/// FasterMP's community on Fluxer: the egui server browser's "Join Us on Fluxer".
pub(crate) const COMMUNITY: &str = "https://fluxer.gg/vqpUIvta";

#[derive(Default)]
enum Step {
    #[default]
    Idle,
    /// The browser is out; the listener waits.
    Waiting,
    /// The browser came back; the server list is finishing.
    Finishing,
    Failed(String),
}

#[derive(Default)]
struct State {
    /// This game's key (hex): a pass for another is no use.
    key: String,
    pass: Option<(Pass, PassData)>,
    step: Step,
    /// The server (its list key and certificate fingerprint) to join once signed in.
    then_join: Option<(String, String)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// What signing in came to, for the next tick.
static FOUND: Mutex<Option<Result<Pass, String>>> = Mutex::new(None);
/// Set to end the listener (a new sign-in, a cancel, an unload).
static STOP: AtomicBool = AtomicBool::new(false);
static LISTENER: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(held.get_or_insert_with(State::default))
}

fn identity(m: &Mod) -> Result<larp_net::Identity, String> {
    larp_net::Identity::load_or_create(&m.data_dir().join("identity.key"))
        .map_err(|e| e.to_string())
}

/// What `pass` says, if it is this game's and still good.
fn usable(pass: &Pass, key: &str) -> Option<PassData> {
    pass.read()
        .filter(|d| d.key.eq_ignore_ascii_case(key) && pass.fresh(fx::now()))
}

/// Makes the stored pass available for disclosed joins.
pub fn start(m: &Mod) {
    let key = identity(m).map(|i| i.public_hex()).unwrap_or_default();
    let pass = std::fs::read_to_string(m.data_dir().join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Pass>(&text).ok())
        .and_then(|p| usable(&p, &key).map(|d| (p, d)));
    if pass.is_some() {
        m.log("fluxer: signed in");
    }
    fx::offer(pass.as_ref().map(|(p, _)| p.clone()));
    with(|s| {
        s.key = key;
        s.pass = pass;
    });
}

/// Ends the listener (on unload).
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
    if let Some(listener) = LISTENER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = listener.join();
    }
    // A completed response may still be queued when Cancel is clicked.
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Opens the browser to sign in; once signed in, joins server `then_join`
/// (its list key and certificate fingerprint), if one.
pub fn sign_in(m: &Mod, then_join: Option<(String, String)>) {
    stop();
    STOP.store(false, Ordering::Relaxed);
    with(|s| s.then_join = None);
    let me = match identity(m) {
        Ok(me) => me,
        Err(e) => {
            return with(|s| {
                s.step = Step::Failed(format!("This game's key could not be read: {e}"))
            });
        }
    };
    let Some((listener, port)) = fx::CALLBACK_PORTS
        .iter()
        .find_map(|&p| TcpListener::bind(("127.0.0.1", p)).ok().map(|l| (l, p)))
    else {
        return with(|s| {
            s.step = Step::Failed(format!(
                "Ports {} to {} on this PC are all in use: close what uses them and try again.",
                fx::CALLBACK_PORTS[0],
                fx::CALLBACK_PORTS[fx::CALLBACK_PORTS.len() - 1]
            ))
        });
    };
    let verifier = fx::random_text(32);
    let state = fx::random_text(16);
    let redirect = fx::redirect_uri(port);
    let url = fx::authorize_url(fx::CLIENT_ID, &redirect, &fx::challenge(&verifier), &state);
    if let Err(e) = open_browser(&url) {
        return with(|s| s.step = Step::Failed(format!("The browser could not be opened: {e}")));
    }
    let site = crate::browse::site(m);
    m.log(&format!("fluxer: waiting for the browser on port {port}"));
    with(|s| {
        s.key = me.public_hex();
        s.step = Step::Waiting;
        s.then_join = then_join;
    });
    let listening = std::thread::Builder::new()
        .name("sixm-fluxer".into())
        .spawn(move || {
            let found = listen(listener, &state).and_then(|code| {
                with(|s| s.step = Step::Finishing);
                let grant = Grant {
                    code,
                    verifier,
                    redirect_uri: redirect,
                };
                fx::sign_in(&site, &grant, &me, &STOP)
            });
            if !STOP.load(Ordering::Relaxed) {
                *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
            }
        });
    match listening {
        Ok(handle) => {
            *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        }
        Err(e) => with(|s| s.step = Step::Failed(format!("Signing in could not start: {e}"))),
    }
}

/// Stops waiting for the browser.
pub fn cancel() {
    stop();
    with(|s| {
        s.step = Step::Idle;
        s.then_join = None;
    });
}

/// Forgets the pass.
pub fn sign_out(m: &Mod) {
    cancel();
    let _ = std::fs::remove_file(m.data_dir().join(FILE));
    fx::offer(None);
    with(|s| s.pass = None);
    m.log("fluxer: signed out");
}

/// Each tick: what signing in came to.
pub fn tick(m: &Mod) {
    let stale = with(|s| {
        if s.pass.as_ref().is_some_and(|(p, d)| fx::now() + 60 >= d.expires || !fx::current(p)) {
            s.pass = None;
            if matches!(s.step, Step::Idle) {
                s.then_join = None;
                s.step = Step::Failed("Fluxer sign-in expired or refused. Sign in again.".into());
            }
            true
        } else {
            false
        }
    });
    if stale {
        fx::offer(None);
        let _ = std::fs::remove_file(m.data_dir().join(FILE));
    }
    let Some(found) = FOUND.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let key = with(|s| s.key.clone());
    match found.and_then(|pass| {
        usable(&pass, &key)
            .map(|d| (pass, d))
            .ok_or_else(|| "The pass from the server list was not for this game.".to_owned())
    }) {
        Ok((pass, data)) => {
            if let Ok(text) = serde_json::to_string_pretty(&pass) {
                let _ = std::fs::create_dir_all(m.data_dir());
                let _ = std::fs::write(m.data_dir().join(FILE), text);
            }
            m.log("fluxer: signed in");
            crate::ui::notify(
                m,
                &format!("Signed in with Fluxer as {}", data.account.shown()),
                5000,
            );
            fx::offer(Some(pass.clone()));
            with(|s| {
                s.pass = Some((pass, data));
                s.step = Step::Idle;
            });
        }
        Err(why) => {
            m.log(&format!("fluxer: not signed in: {why}"));
            with(|s| {
                s.step = Step::Failed(why);
                s.then_join = None;
            });
        }
    }
}

/// The server to join now that signing in is done, if one was waiting.
pub fn take_join() -> Option<(String, String)> {
    with(|s| {
        if s.pass.is_some() && matches!(s.step, Step::Idle) {
            s.then_join.take()
        } else {
            None
        }
    })
}

/// The signed-in account's profile picture, for the F8 page: keyed by its
/// account ID and avatar hash.
static PICTURE: Mutex<Option<((String, String), Picture)>> = Mutex::new(None);

enum Picture {
    Loading,
    Shown(String),
    /// The download failed then: tried again after [`PICTURE_AGAIN`].
    Failed(std::time::Instant),
}

/// A picture that could not be downloaded is tried again after this long.
const PICTURE_AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

/// The profile picture of the account signed in, as a `data:` URL the page
/// can show (its rules allow no other images). The first call for an account
/// starts one download in the background; None until it is done, and for an
/// account with no picture.
pub fn picture() -> Option<String> {
    let key = with(|s| s.pass.as_ref().and_then(|(_, d)| Some((d.account.id.clone(), d.account.avatar.clone()?))))?;
    let mut p = PICTURE.lock().unwrap_or_else(|e| e.into_inner());
    match p.as_ref() {
        Some((k, Picture::Shown(shown))) if *k == key => return Some(shown.clone()),
        Some((k, Picture::Loading)) if *k == key => return None,
        Some((k, Picture::Failed(at))) if *k == key && at.elapsed() < PICTURE_AGAIN => return None,
        _ => {}
    }
    *p = Some((key.clone(), Picture::Loading));
    drop(p);
    std::thread::spawn(move || {
        let got = match fx::fetch_avatar(&key.0, &key.1) {
            Ok(png) => {
                use base64::Engine;
                Picture::Shown(format!("data:image/webp;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
            }
            Err(_) => Picture::Failed(std::time::Instant::now()),
        };
        let mut p = PICTURE.lock().unwrap_or_else(|e| e.into_inner());
        // Only if the account is still the one it was fetched for.
        if p.as_ref().is_some_and(|(k, _)| *k == key) {
            *p = Some((key, got));
        }
    });
    None
}

/// What the menu shows.
pub struct View {
    /// The account signed in, by the name it shows.
    pub account: Option<String>,
    /// Its username, for a player name.
    pub username: Option<String>,
    /// Waiting for the browser.
    pub waiting: bool,
    /// The browser came back; the server list is finishing.
    pub finishing: bool,
    pub failed: Option<String>,
}

pub fn view() -> View {
    with(|s| View {
        account: s.pass.as_ref().map(|(_, d)| d.account.shown().to_owned()),
        username: s.pass.as_ref().map(|(_, d)| d.account.username.clone()),
        waiting: matches!(s.step, Step::Waiting),
        finishing: matches!(s.step, Step::Finishing),
        failed: match &s.step {
            Step::Failed(why) => Some(why.clone()),
            _ => None,
        },
    })
}

/// Opens `url` in the player's browser.
pub(crate) fn open_browser(url: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // No shell between: the URL's `&`s stay as they are.
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
    }
}

/// Waits for the browser to come back with a code for `state`.
fn listen(listener: TcpListener, state: &str) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        if STOP.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(answer) = answer(stream, state) {
                    return answer;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("The browser did not come back within 5 minutes. Try again.".into())
}

/// Reads one request: the answer if it is Fluxer's, `None` for anything else.
fn answer(mut stream: TcpStream, state: &str) -> Option<Result<String, String>> {
    stream.set_nonblocking(false).ok()?;
    let poll = Some(Duration::from_millis(100));
    stream.set_read_timeout(poll).ok()?;
    stream.set_write_timeout(poll).ok()?;
    let until = Instant::now() + Duration::from_secs(5);
    let mut request = Vec::new();
    let mut buf = [0u8; 2048];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 16 * 1024 {
        if STOP.load(Ordering::Relaxed) || Instant::now() >= until {
            return None;
        }
        match stream.read(&mut buf) {
            Ok(0) => return None,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => continue,
            Err(_) => return None,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
    }
    if !request.windows(4).any(|w| w == b"\r\n\r\n") {
        return None;
    }
    let text = String::from_utf8_lossy(&request);
    let target = text
        .lines()
        .next()?
        .strip_prefix("GET ")?
        .split(' ')
        .next()?
        .to_owned();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    if path != fx::CALLBACK_PATH || fx::query_value(query, "state").as_deref() != Some(state) {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return None;
    }
    let result = parse(query, state);
    let (title, body) = match &result {
        Ok(_) => (
            "Finishing sign-in",
            "You can close this tab. Check the result in the game.",
        ),
        Err(_) => (
            "Not signed in",
            "Signing in did not finish. Go back to the game and try again.",
        ),
    };
    let page = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>FasterMP: {title}</title></head>\
<body style=\"font-family:sans-serif;background:#16161c;color:#eee;display:flex;align-items:center;justify-content:center;height:100vh;margin:0\">\
<div><h1 style=\"color:#ff5fa2\">FasterMP: {title}</h1><p>{body}</p></div></body></html>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    Some(result)
}

/// The code in Fluxer's answer, if it is the one asked for.
fn parse(query: &str, state: &str) -> Result<String, String> {
    if fx::query_value(query, "state").as_deref() != Some(state) {
        return Err("The answer from the browser was not for this sign-in. Try again.".into());
    }
    if let Some(error) = fx::query_value(query, "error") {
        return Err(match error.as_str() {
            "access_denied" => "Signing in was cancelled in the browser.".into(),
            _ => format!("Fluxer did not sign you in ({error})."),
        });
    }
    fx::query_value(query, "code")
        .filter(|c| !c.is_empty())
        .ok_or_else(|| "Fluxer sent no code. Try again.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_answer_for_this_sign_in_is_taken() {
        assert_eq!(parse("code=abc&state=s1", "s1"), Ok("abc".into()));
        assert!(parse("code=abc&state=other", "s1").is_err());
        assert!(parse("code=abc", "s1").is_err());
        assert_eq!(
            parse("error=access_denied&state=s1", "s1"),
            Err("Signing in was cancelled in the browser.".into())
        );
        assert!(parse("state=s1", "s1").is_err());
    }

    #[test]
    fn the_listener_answers_the_browser_and_ignores_other_requests() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let waiting = std::thread::spawn(move || listen(listener, "st"));
        let ask = |path: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
            let mut reply = String::new();
            let _ = s.read_to_string(&mut reply);
            reply
        };
        assert!(ask("/favicon.ico").starts_with("HTTP/1.1 404"));
        assert!(ask("/fluxer?code=other&state=stale").starts_with("HTTP/1.1 404"));
        let reply = ask("/fluxer?code=the%20code&state=st");
        assert!(
            reply.starts_with("HTTP/1.1 200") && reply.contains("Finishing sign-in"),
            "{reply}"
        );
        assert_eq!(waiting.join().unwrap(), Ok("the code".into()));
    }
}
