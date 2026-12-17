//! Signing in with Fluxer (<https://fluxer.com>), the chat FasterMP's community
//! is on.
//!
//! A game signs in through the player's browser: Fluxer's OAuth2 with PKCE,
//! answered on a port of this PC ([`redirect_uri`]). The code it gets is no
//! use without the application's secret, which only the server list has (in
//! its environment: `apps/sixm-list`, `lib/fluxer.js`). So the game sends the
//! code there ([`sign_in`]); the list asks Fluxer who signed in, revokes
//! Fluxer's tokens at once, and answers with a [`Pass`]: the Fluxer account
//! and the game's key, signed with the list's pass key ([`ISSUER`]).
//!
//! A disclosed, pinned join sends a pass in Proof only when required. A server
//! checks the signature, the signer and that the key is the one the game
//! proves it holds. A server can let in only players with a pass. Servers
//! need no secret, and ask nothing of Fluxer or the list.
//!
//! The wire fields are optional: older games send no pass, older
//! servers read none.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::identity::{self, Identity};

/// FasterMP's Fluxer application (its id is public; its secret is only in the
/// server list's environment).
pub const CLIENT_ID: &str = "1581318667008737280";
/// The public half of the server list's pass key: every server takes passes
/// it signed.
pub const ISSUER: &str = "98e4cfd583c96b5de152ed33a48c44050c50c15b7bdaeab7d1fc16def7917012";
/// Whether `id` looks like a Fluxer account ID: digits, at most 32. Only such
/// an ID is logged, passed on to other players or made into a link.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_digit())
}

/// The web page of Fluxer account `id`: its profile in Fluxer's web app
/// (`endpoints.webapp` in `https://fluxer.com/.well-known/fluxer`, at its
/// `/users/:userId` route). None for anything but a valid ID.
pub fn profile_url(id: &str) -> Option<String> {
    valid_id(id).then(|| format!("https://fluxer.com/users/{id}"))
}

/// Fluxer's image host (`endpoints.media` in
/// `https://fluxer.com/.well-known/fluxer`).
pub const MEDIA: &str = "https://fluxerusercontent.com";

/// Account `id`'s profile picture with avatar `hash`: a small still WebP, from
/// the media host's `/avatars/{user_id}/{hash}.{ext}` route. None unless the
/// ID and hash are both plain (so nothing else can end up in the path).
pub fn avatar_url(id: &str, hash: &str) -> Option<String> {
    let plain = !hash.is_empty() && hash.len() <= 80 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    (valid_id(id) && plain).then(|| format!("{MEDIA}/avatars/{id}/{hash}.webp?size=64&animated=false"))
}

/// Downloads [`avatar_url`]: WebP bytes, at most 16 KiB. The picture goes to
/// the F8 page in a message of its own, and those are at most 32 KiB.
pub fn fetch_avatar(id: &str, hash: &str) -> Result<Vec<u8>, String> {
    let url = avatar_url(id, hash).ok_or("not a Fluxer avatar")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(8)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut r = agent.get(&url).call().map_err(|e| e.to_string())?;
    if r.status() != 200 {
        return Err(format!("status {}", r.status()));
    }
    let bytes = r.body_mut().with_config().limit(16 * 1024).read_to_vec().map_err(|e| e.to_string())?;
    // Only a WebP is passed on to the page.
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err("not a WebP".into());
    }
    Ok(bytes)
}

/// Fluxer's public API (`endpoints.api_public` in
/// `https://fluxer.com/.well-known/fluxer`).
pub const API: &str = "https://fluxer.com/api";
/// The ports a game listens on for the browser's answer, tried in turn. Each
/// one's [`redirect_uri`] is registered on the Fluxer application.
pub const CALLBACK_PORTS: [u16; 3] = [53682, 53683, 53684];
/// The path the browser comes back to.
pub const CALLBACK_PATH: &str = "/fluxer";
/// What is asked of Fluxer: who the player is, nothing more.
pub const SCOPE: &str = "identify";
/// How long a pass lets a player in (as the list issues them).
pub const PASS_LASTS: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The most a pass's data may be.
const PASS_MOST: usize = 4096;
/// Why a server that lets in only signed-in players refused one. It starts
/// as the game knows it, to offer signing in.
pub const REQUIRED: &str = "Fluxer sign-in required: this server lets in only players signed in with Fluxer. \
Sign in from the server browser (F8), then join again.";

/// A Fluxer account, as Fluxer told the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Fluxer's id for it (a snowflake, kept as its digits).
    pub id: String,
    pub username: String,
    /// The name it shows, where it has one.
    #[serde(default)]
    pub global_name: Option<String>,
    /// Its avatar's hash, where it has one.
    #[serde(default)]
    pub avatar: Option<String>,
}

impl Account {
    /// The name to show for it.
    pub fn shown(&self) -> &str {
        self.global_name
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(&self.username)
    }
}

/// What a game got back from Fluxer, for the list to redeem.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub code: String,
    /// PKCE: what the challenge sent to Fluxer was made from.
    pub verifier: String,
    /// The address Fluxer sent the code to (sent again with it).
    pub redirect_uri: String,
}

/// A Fluxer account and a game's key, signed: `data` is [`PassData`] as JSON,
/// and the signature is of exactly those bytes, so no one has to write them
/// the same way twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    pub data: String,
    /// The issuer's signature (hex) of `data`.
    pub signature: String,
}

/// What a pass says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassData {
    /// The format: 1.
    pub v: u32,
    pub account: Account,
    /// The game's public key (hex): only that game can use the pass.
    pub key: String,
    /// The signer's public key (hex).
    pub issuer: String,
    /// Seconds since 1970.
    pub issued: u64,
    pub expires: u64,
}

/// Why a pass was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    Unreadable,
    NotTrusted,
    OtherKey,
    Expired,
    BadSignature,
}

impl std::fmt::Display for Unfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Unfit::Unreadable => "it could not be read",
            Unfit::NotTrusted => "signed by a key this server does not trust",
            Unfit::OtherKey => "made for another player's key",
            Unfit::Expired => "expired",
            Unfit::BadSignature => "its signature does not match",
        })
    }
}

impl Pass {
    /// A pass for `account` and the game holding `key`, signed by `issuer`
    /// (as the list makes them; here for tests and for anyone running their
    /// own).
    pub fn issue(issuer: &Identity, account: Account, key: &str, now: u64) -> Pass {
        let data = PassData {
            v: 1,
            account,
            key: key.to_ascii_lowercase(),
            issuer: issuer.public_hex(),
            issued: now,
            expires: now + PASS_LASTS.as_secs(),
        };
        let data = serde_json::to_string(&data).unwrap_or_default();
        let signature = issuer.sign_hex(data.as_bytes());
        Pass { data, signature }
    }

    /// What it says, unchecked.
    pub fn read(&self) -> Option<PassData> {
        if self.data.len() > PASS_MOST {
            return None;
        }
        serde_json::from_str::<PassData>(&self.data)
            .ok()
            .filter(|d| d.v == 1)
    }

    /// What it says, if it lets the game holding `key` in where passes signed
    /// by `trusted` keys (hex) are taken.
    pub fn check(&self, key: &str, trusted: &[String], now: u64) -> Result<PassData, Unfit> {
        let data = self.read().ok_or(Unfit::Unreadable)?;
        if !trusted.iter().any(|t| t.eq_ignore_ascii_case(&data.issuer)) {
            return Err(Unfit::NotTrusted);
        }
        if !data.key.eq_ignore_ascii_case(key) {
            return Err(Unfit::OtherKey);
        }
        if now >= data.expires || data.issued > now + 300 {
            return Err(Unfit::Expired);
        }
        if !identity::verify(&data.issuer, self.data.as_bytes(), &self.signature) {
            return Err(Unfit::BadSignature);
        }
        Ok(data)
    }

    /// Whether it is still good at `now` (and a while after: one about to
    /// expire is not worth sending).
    pub fn fresh(&self, now: u64) -> bool {
        self.read().is_some_and(|d| now + 60 < d.expires)
    }
}

/// The keys whose passes a server takes: the list's, and `also`.
pub fn trusted(also: &[String]) -> Vec<String> {
    let mut keys = vec![ISSUER.to_owned()];
    for key in also {
        if !keys.iter().any(|k| k.eq_ignore_ascii_case(key)) {
            keys.push(key.to_ascii_lowercase());
        }
    }
    keys
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The pass available for disclosed joins.
static OFFER: Mutex<Option<Pass>> = Mutex::new(None);

/// Tests that set [`offer`] hold this: it is one for the whole process.
#[cfg(test)]
pub(crate) static TEST_OFFER: Mutex<()> = Mutex::new(());

/// Sets the pass available for disclosed joins.
pub fn offer(pass: Option<Pass>) {
    *OFFER.lock().unwrap_or_else(|e| e.into_inner()) = pass;
}

pub(crate) fn for_proof(share: bool, required: Option<bool>, key: &str) -> Option<Pass> {
    if !share || required != Some(true) {
        return None;
    }
    OFFER.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        .filter(|p| p.fresh(now()) && p.read().is_some_and(|d| d.key.eq_ignore_ascii_case(key)))
        .cloned()
}

/// A delayed rejection must not invalidate a later sign-in.
pub(crate) fn rejected(pass: &Pass) {
    let mut current = OFFER.lock().unwrap_or_else(|e| e.into_inner());
    if current.as_ref() == Some(pass) {
        *current = None;
    }
}

/// The UI also checks expiry while the browser stays open.
pub fn current(pass: &Pass) -> bool {
    OFFER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() == Some(pass)
}

/// The address Fluxer sends the browser back to, on `port`.
pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}{CALLBACK_PATH}")
}

/// Random bytes, base64url: a PKCE verifier (43 letters) or a state.
pub fn random_text(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b);
    base64url(&b)
}

/// The PKCE challenge (S256) for `verifier`.
pub fn challenge(verifier: &str) -> String {
    base64url(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref())
}

fn base64url(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// `text` for a URL's query.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A query's `name`, decoded.
pub fn query_value(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (k == name).then(|| decode(v))
    })
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(
                    std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""),
                    16,
                ) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where the browser goes to sign in.
pub fn authorize_url(client_id: &str, redirect_uri: &str, challenge: &str, state: &str) -> String {
    format!(
        "{API}/v1/oauth2/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        encode(client_id),
        encode(redirect_uri),
        encode(SCOPE),
        encode(state),
        encode(challenge),
    )
}

/// What a game signs to show the list the pass is for its key.
pub fn signed_request(key: &str, code: &str) -> String {
    format!("sixm fluxer sign-in 1\n{key}\n{code}")
}

/// Has the list at `list` (the site's address) finish signing in with
/// `grant`, for the game holding `identity`. Blocks for the request (Fluxer
/// is asked in turn: at most 30 s).
pub fn sign_in(list: &str, grant: &Grant, identity: &Identity, stop: &AtomicBool) -> Result<Pass, String> {
    #[derive(Serialize)]
    struct Ask<'a> {
        code: &'a str,
        verifier: &'a str,
        redirect_uri: &'a str,
        key: &'a str,
        signature: &'a str,
    }
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        pass: Option<Pass>,
        #[serde(default)]
        error: Option<String>,
    }
    let key = identity.public_hex();
    let signature = identity.sign_hex(signed_request(&key, &grant.code).as_bytes());
    let body = serde_json::to_string(&Ask {
        code: &grant.code,
        verifier: &grant.verifier,
        redirect_uri: &grant.redirect_uri,
        key: &key,
        signature: &signature,
    })
    .map_err(|e| e.to_string())?;
    let text = exchange(list, &body, stop).map_err(|_| "The server list could not be reached. Try signing in again.".to_owned())?;
    let answer: Option<Answer> = serde_json::from_str(&text).ok();
    if answer.as_ref().is_some_and(|a| a.error.is_some()) {
        return Err("The server list declined sign-in. Try again.".into());
    }
    let pass = answer
        .and_then(|a| a.pass)
        .ok_or_else(|| "The server list's answer could not be read.".to_owned())?;
    match pass.read() {
        Some(data) if data.key.eq_ignore_ascii_case(&key) => Ok(pass),
        _ => Err("The server list's answer was not a pass for this game.".into()),
    }
}

// Keep blocking DNS/TLS outside the DLL. Only a requested sign-in needs
// the system curl. Never put the grant in arguments, a file or a log.
fn exchange(list: &str, body: &str, stop: &AtomicBool) -> std::io::Result<String> {
    use std::io::{Error, Read, Write};
    use std::process::{Command, Stdio};
    use std::time::Instant;

    if !list.starts_with("https://") || stop.load(Ordering::Relaxed) {
        return Err(Error::other("sign-in unavailable"));
    }
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        use std::os::windows::ffi::OsStringExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetSystemDirectoryW(path: *mut u16, capacity: u32) -> u32;
        }
        let mut path = [0u16; 1024];
        // SAFETY: the writable buffer has the declared capacity in UTF-16 units.
        let len = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
        if len == 0 || len >= path.len() {
            return Err(Error::other("no system directory"));
        }
        let dir = std::path::PathBuf::from(std::ffi::OsString::from_wide(&path[..len]));
        let mut cmd = Command::new(dir.join("curl.exe"));
        cmd.current_dir(dir);
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("/usr/bin/curl");

    let mut child = cmd.args(["-q", "--silent", "--globoff", "--proto", "=https",
            "--max-time", "30", "--max-filesize", "65536", "--fail",
            "--header", "Content-Type: application/json", "--data-binary", "@-", "--url"])
        .arg(format!("{}/api/fluxer", list.trim_end_matches('/')))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    std::thread::scope(|scope| {
        // Killing our child closes both pipes. Scope joins the pipe worker
        // on every return, including cancellation and failed requests.
        let io = std::thread::Builder::new().spawn_scoped(scope, move || {
            input.write_all(body.as_bytes())?;
            drop(input);
            let mut text = String::new();
            output.take(65537).read_to_string(&mut text)?;
            if text.len() > 65536 {
                return Err(Error::other("oversize answer"));
            }
            Ok(text)
        });
        let started = Instant::now();
        while io.is_ok() && !stop.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(31) {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => {
                    return io?.join().map_err(|_| Error::other("sign-in stopped"))?;
                }
                Ok(Some(_)) => return Err(Error::other("sign-in failed")),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(Error::other("sign-in stopped"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_avatar_url_is_built_only_from_a_plain_id_and_hash() {
        assert_eq!(
            avatar_url("1234567890", "a_0f9e").as_deref(),
            Some("https://fluxerusercontent.com/avatars/1234567890/a_0f9e.webp?size=64&animated=false")
        );
        assert_eq!(avatar_url("12x", "abc"), None);
        assert_eq!(avatar_url("123", "../x"), None);
        assert_eq!(avatar_url("123", "a.png?x"), None);
        assert_eq!(avatar_url("123", ""), None);
    }

    fn account() -> Account {
        Account {
            id: "1234567890123456789".into(),
            username: "sam_99".into(),
            global_name: Some("Sam".into()),
            avatar: None,
        }
    }

    #[test]
    fn a_pass_lets_in_only_its_key_from_a_trusted_signer_until_it_expires() {
        let server = Identity::generate().unwrap();
        let player = Identity::generate().unwrap();
        let other = Identity::generate().unwrap();
        let trusted = vec![server.public_hex()];
        let now = 1_800_000_000;
        let pass = Pass::issue(&server, account(), &player.public_hex(), now);
        assert_eq!(
            pass.check(&player.public_hex(), &trusted, now + 10)
                .map(|d| d.account),
            Ok(account())
        );
        assert!(
            pass.check(&player.public_hex().to_ascii_uppercase(), &trusted, now)
                .is_ok()
        );
        assert_eq!(
            pass.check(&other.public_hex(), &trusted, now),
            Err(Unfit::OtherKey)
        );
        assert_eq!(
            pass.check(&player.public_hex(), &[other.public_hex()], now),
            Err(Unfit::NotTrusted)
        );
        assert_eq!(
            pass.check(&player.public_hex(), &trusted, now + PASS_LASTS.as_secs()),
            Err(Unfit::Expired)
        );
        let mut forged = pass.clone();
        forged.data = forged.data.replace("1234567890123456789", "1");
        assert_eq!(
            forged.check(&player.public_hex(), &trusted, now),
            Err(Unfit::BadSignature)
        );
        let mut garbled = pass.clone();
        garbled.data.push('}');
        assert_eq!(
            garbled.check(&player.public_hex(), &trusted, now),
            Err(Unfit::Unreadable)
        );
        // As it goes over the wire and comes back.
        let back: Pass = serde_json::from_str(&serde_json::to_string(&pass).unwrap()).unwrap();
        assert!(back.check(&player.public_hex(), &trusted, now).is_ok());
        assert!(pass.fresh(now) && !pass.fresh(now + PASS_LASTS.as_secs() - 30));
    }

    #[test]
    fn a_pass_the_list_made_is_taken() {
        // Made by apps/sixm-list/lib/fluxer.js (issuePass), with a throwaway key.
        let issuer = "76a875359577e2cc325714fbb7f2088be66d4031073d3db9e56565acfa091014";
        let pass = Pass {
            data: r#"{"v":1,"account":{"id":"1234567890123456789","username":"sam_99","global_name":"Sâm \"S\"","avatar":null},"key":"abababababababababababababababababababababababababababababababab","issuer":"76a875359577e2cc325714fbb7f2088be66d4031073d3db9e56565acfa091014","issued":1800000000,"expires":1802592000}"#.into(),
            signature: "a93b8972020ddde8add49ed8fc3a3a3157b4327286e653911362f6a3a3f35aa0865462e86cc10a4e9935496348de96e74b5360fe80bf6bc0749aad1033acee06".into(),
        };
        let data = pass
            .check(&"ab".repeat(32), &trusted(&[issuer.into()]), 1_800_000_100)
            .unwrap();
        assert_eq!(data.account.shown(), "Sâm \"S\"");
        assert_eq!(data.account.avatar, None);
        assert_eq!(
            pass.check(&"ab".repeat(32), &trusted(&[]), 1_800_000_100),
            Err(Unfit::NotTrusted)
        );
        assert_eq!(
            trusted(&[ISSUER.to_ascii_uppercase()]),
            vec![ISSUER.to_owned()]
        );
    }

    #[test]
    fn pkce_matches_the_rfc_example() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(random_text(32).len(), 43);
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
    }

    #[test]
    fn only_a_valid_id_makes_a_profile_link() {
        assert_eq!(profile_url("1580248110569881601").as_deref(), Some("https://fluxer.com/users/1580248110569881601"));
        for bad in ["", "12a", "../me", "1 2", "https://x", &"1".repeat(33)] {
            assert_eq!(profile_url(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn urls_and_queries() {
        let url = authorize_url("42", &redirect_uri(53682), "abc", "s t");
        assert!(url.starts_with(
            "https://fluxer.com/api/v1/oauth2/authorize?response_type=code&client_id=42&"
        ));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A53682%2Ffluxer"));
        assert!(url.contains("state=s%20t"));
        assert!(url.contains("code_challenge_method=S256"));
        assert_eq!(
            query_value("code=a%2Fb&state=x+y", "code").as_deref(),
            Some("a/b")
        );
        assert_eq!(
            query_value("code=a%2Fb&state=x+y", "state").as_deref(),
            Some("x y")
        );
        assert_eq!(query_value("error=access_denied", "code"), None);
        assert_eq!(query_value("code=50%", "code").as_deref(), Some("50%"));
    }

    #[test]
    fn cancellation_and_plain_http_stop_before_starting_a_request() {
        assert!(exchange("https://invalid.invalid", "", &AtomicBool::new(true)).is_err());
        assert!(exchange("http://invalid.invalid", "", &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn only_disclosed_required_joins_get_a_fresh_pass() {
        let _offer = TEST_OFFER.lock().unwrap_or_else(|e| e.into_inner());
        let pass = Pass::issue(&Identity::generate().unwrap(), account(), "ab", now());
        offer(Some(pass.clone()));
        assert_eq!(for_proof(true, None, "ab"), None);
        assert_eq!(for_proof(true, Some(false), "ab"), None);
        assert_eq!(for_proof(false, Some(true), "ab"), None);
        assert_eq!(for_proof(true, Some(true), "cd"), None);
        assert_eq!(for_proof(true, Some(true), "ab"), Some(pass.clone()));
        let old = Pass::issue(&Identity::generate().unwrap(), account(), "ab", 0);
        rejected(&old);
        assert!(current(&pass));
        rejected(&pass);
        assert!(!current(&pass));
        offer(Some(old));
        assert_eq!(for_proof(true, Some(true), "ab"), None);
        offer(None);
        let me = Identity::generate().unwrap();
        assert!(identity::verify(
            &me.public_hex(),
            signed_request(&me.public_hex(), "c").as_bytes(),
            &me.sign_hex(format!("sixm fluxer sign-in 1\n{}\nc", me.public_hex()).as_bytes())
        ));
    }
}
