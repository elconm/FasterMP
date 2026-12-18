//! The server list: a website (`apps/sixm-list`, on Vercel) where sixm
//! servers put themselves and games find them.
//!
//! A server sends a [`heartbeat`] every [`HEARTBEAT_EVERY`]: its
//! [`Listing`] with its key and the time, as a JSON string, signed with the
//! server's key. The list keeps a server for five minutes past its last
//! heartbeat, and only a heartbeat signed by the same key updates it, so no
//! one else can change or take over a listing. [`fetch`] reads the list.
//!
//! A server with no address of its own is listed at the address its
//! heartbeats come from (a port-forwarded home server); `public` names
//! another (a tunnel's, such as playit.gg's).
//!
//! A server may have an icon: [`Listing::icon`] names it, [`icon`] gets it
//! to the list and back.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{Error, Identity};

pub mod icon;

/// How often a server tells the list it is still up. Every heartbeat is a
/// paid function call on the list's host, so not more often than needed:
/// player counts on the list lag by up to this much.
pub const HEARTBEAT_EVERY: Duration = Duration::from_secs(90);
/// The least time between two heartbeats of one server: the list refuses
/// one sooner than 10 s after the last (429), and this leaves room for the
/// time a request takes.
pub const HEARTBEAT_GAP: Duration = Duration::from_secs(12);
/// The heartbeat for a list that doesn't say how long it keeps a server
/// (the old rate, safe for any list).
pub const HEARTBEAT_OLD: Duration = Duration::from_secs(30);
/// Time kept back from a list's `keep_for` for a late or slow heartbeat.
pub const BEAT_SLACK: Duration = Duration::from_secs(30);

/// How often to beat for the list that answered `body`: a third of the
/// `keep_for` it reports less [`BEAT_SLACK`], so two lost heartbeats in a row
/// still leave the third time to arrive, and never more often than
/// [`HEARTBEAT_GAP`] or less often than [`HEARTBEAT_EVERY`]. A list that
/// doesn't report it gets [`HEARTBEAT_OLD`].
pub fn beat_every(body: &str) -> Duration {
    let keep = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| v["keep_for"].as_u64());
    match keep {
        Some(secs) => Duration::from_secs(secs.saturating_sub(BEAT_SLACK.as_secs()) / 3).clamp(HEARTBEAT_GAP, HEARTBEAT_EVERY),
        None => HEARTBEAT_OLD,
    }
}
/// The list's address unless one is given (the deployed site's API).
pub const DEFAULT_LIST: &str = "https://sixm-servers.vercel.app";

/// What a server says about itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Listing {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Where players connect: a host or ip, `None` for the address the
    /// heartbeat comes from.
    #[serde(default)]
    pub address: Option<String>,
    pub port: u16,
    #[serde(default)]
    pub players: Vec<String>,
    /// Total when only some names fit in the reply. Absent on older lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_count: Option<u32>,
    pub max_players: u32,
    /// The server certificate's SHA-256 (hex): a game joining from the list
    /// checks it, so a server can't be stood in for.
    pub fingerprint: String,
    /// The protocol it speaks ([`crate::proto::VERSION`]).
    pub version: u32,
    /// Its icon's SHA-256 (hex, [`icon::hash`]): the list serves it at
    /// [`icon::url`]. None for no icon, the initials instead. Older lists
    /// and games don't know it and leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl Listing {
    /// A partial list of names is still a lower bound on occupancy.
    pub fn occupancy(&self) -> usize {
        let reported = self.player_count.unwrap_or(0).min(self.max_players);
        self.players.len().max(reported as usize)
    }

    /// Send the count only when it adds information to the names.
    pub(crate) fn count_for(&self, names: usize) -> Option<u32> {
        let total = self.occupancy().min(self.max_players as usize);
        (total > names).then_some(total as u32)
    }
}

/// A listing as signed: the listing, whose it is, and when.
#[derive(Serialize, Deserialize)]
struct Signed {
    #[serde(flatten)]
    listing: Listing,
    key: String,
    time: u64,
}

/// A heartbeat's body.
#[derive(Serialize, Deserialize)]
struct Beat {
    payload: String,
    sig: String,
}

/// A server on the list.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Listed {
    #[serde(flatten)]
    pub listing: Listing,
    /// The server's key (hex).
    pub key: String,
    /// Where to connect, `host:port`, as the list worked it out.
    pub join: String,
    /// Unix seconds of its last heartbeat.
    pub seen: u64,
}

#[derive(Deserialize)]
struct ServerList {
    servers: Vec<Listed>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).http_status_as_error(false).build().into()
}

fn api(list: &str, path: &str) -> String {
    format!("{}/api/{path}", list.trim_end_matches('/'))
}

/// The body of a heartbeat for `listing`, signed with `identity`, at `time`
/// (unix seconds).
pub fn beat_body(identity: &Identity, listing: &Listing, time: u64) -> Result<String, Error> {
    // The list shows at most 256 names. Cap before signing so a full
    // 1024-slot server can still fit its heartbeat in the list's 32 KiB.
    let mut signed = Signed {
        listing: listing.clone(),
        key: identity.public_hex(),
        time,
    };
    signed.listing.players.truncate(256);
    loop {
        let names = signed.listing.players.len();
        signed.listing.player_count = listing.count_for(names);
        let payload = serde_json::to_string(&signed)?;
        let sig = identity.sign_hex(payload.as_bytes());
        let body = serde_json::to_string(&Beat { payload, sig })?;
        // Multibyte names and escaping inside the signed JSON can still
        // overflow the byte budget. Never cut a name or change the count.
        if body.len() <= 32 * 1024 || names == 0 {
            return Ok(body);
        }
        let mut excess = body.len() - 32 * 1024;
        while excess > 0
            && let Some(name) = signed.listing.players.pop()
        {
            // The payload is itself a JSON string. Discount the outer
            // quotes and include the comma if another name precedes it.
            let quoted = serde_json::to_string(&serde_json::to_string(&name)?)?;
            let comma = usize::from(!signed.listing.players.is_empty());
            excess = excess.saturating_sub(quoted.len() - 2 + comma);
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Tells the list at `list` (the site's address) that this server is up.
/// Blocks for the request (at most 10 s).
pub fn heartbeat(list: &str, identity: &Identity, listing: &Listing) -> Result<String, Error> {
    let body = beat_body(identity, listing, now())?;
    let mut r = agent()
        .post(&api(list, "heartbeat"))
        .header("Content-Type", "application/json")
        .send(body.as_bytes())
        .map_err(|e| Error::Io(format!("the list: {e}")))?;
    let status = r.status();
    let text = r.body_mut().read_to_string().unwrap_or_default();
    if !status.is_success() {
        return Err(Error::Refused(format!("the list said {status}: {}", text.trim())));
    }
    Ok(text)
}

/// Tells the list this server is going (it would drop off in five minutes
/// anyway).
pub fn goodbye(list: &str, identity: &Identity) -> Result<(), Error> {
    let payload = serde_json::to_string(&serde_json::json!({ "key": identity.public_hex(), "time": now(), "gone": true }))?;
    let sig = identity.sign_hex(payload.as_bytes());
    let body = serde_json::to_string(&Beat { payload, sig })?;
    agent()
        .post(&api(list, "heartbeat"))
        .header("Content-Type", "application/json")
        .send(body.as_bytes())
        .map_err(|e| Error::Io(format!("the list: {e}")))?;
    Ok(())
}

/// The servers on the list at `list`. Blocks for the request (at most 10 s).
pub fn fetch(list: &str) -> Result<Vec<Listed>, Error> {
    let mut r = agent().get(&api(list, "servers")).call().map_err(|e| Error::Io(format!("the list: {e}")))?;
    let status = r.status();
    let text = r.body_mut().read_to_string().map_err(|e| Error::Io(format!("the list: {e}")))?;
    if !status.is_success() {
        return Err(Error::Refused(format!("the list said {status}: {}", text.trim())));
    }
    Ok(serde_json::from_str::<ServerList>(&text)?.servers)
}

/// A post on the list's news (`/api/news`), for the F8 browser.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct News {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub date: String,
}

#[derive(Deserialize)]
struct NewsList {
    #[serde(default)]
    news: Vec<News>,
}

/// The list's news, newest first. A list without news (an older one) answers
/// 404: an error, and the browser shows none.
pub fn news(list: &str) -> Result<Vec<News>, Error> {
    let mut r = agent().get(&api(list, "news")).call().map_err(|e| Error::Io(format!("the news: {e}")))?;
    let status = r.status();
    let text = r.body_mut().with_config().limit(64 * 1024).read_to_string().map_err(|e| Error::Io(format!("the news: {e}")))?;
    if !status.is_success() {
        return Err(Error::Refused(format!("the news: {status}")));
    }
    Ok(parse_news(&text)?)
}

fn parse_news(text: &str) -> Result<Vec<News>, serde_json::Error> {
    let mut news = serde_json::from_str::<NewsList>(text)?.news;
    news.retain(|n| !n.title.trim().is_empty());
    news.truncate(20);
    Ok(news)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_heartbeat_follows_what_the_list_keeps() {
        use super::*;
        assert_eq!(beat_every(r#"{"ok":true,"keep_for":300}"#), HEARTBEAT_EVERY);
        assert_eq!(beat_every(r#"{"ok":true,"keep_for":180}"#), Duration::from_secs(50));
        // Two lost beats still leave the third time before the list lets go.
        for keep in [60u64, 120, 180, 300, 600] {
            let every = beat_every(&format!(r#"{{"keep_for":{keep}}}"#));
            assert!(every * 3 + Duration::from_secs(10) <= Duration::from_secs(keep).max(HEARTBEAT_GAP * 3 + Duration::from_secs(10)), "keep_for {keep}: {every:?}");
        }
        assert_eq!(beat_every(r#"{"ok":true,"keep_for":20}"#), HEARTBEAT_GAP);
        assert_eq!(beat_every(r#"{"ok":true}"#), HEARTBEAT_OLD);
        assert_eq!(beat_every("not json"), HEARTBEAT_OLD);
    }

    use super::*;

    #[test]
    fn news_without_a_title_is_left_out() {
        let news = parse_news(r#"{"news":[{"title":"A new server browser","body":"F8","date":"2026-12-16"},{"body":"no title"},{"title":" "}],"more":1}"#).unwrap();
        assert_eq!(news, [News { title: "A new server browser".into(), body: "F8".into(), date: "2026-12-16".into() }]);
        assert!(parse_news("{}").unwrap().is_empty());
        assert!(parse_news("[").is_err());
    }

    #[test]
    fn occupancy_respects_names_and_capacity() {
        let mut l = Listing {
            players: vec!["a".into(), "b".into()],
            max_players: 8,
            ..Default::default()
        };
        for (count, want) in [(None, 2), (Some(1), 2), (Some(5), 5), (Some(u32::MAX), 8)] {
            l.player_count = count;
            assert_eq!(l.occupancy(), want);
        }
        l.max_players = 0;
        assert_eq!(l.occupancy(), 2);
    }

    #[test]
    fn full_servers_fit_a_signed_heartbeat() {
        let id = Identity::generate().unwrap();
        for name in ["a".repeat(32), "🚗".repeat(32), "\"".repeat(32)] {
            let listing = Listing {
                name: "full".into(),
                players: vec![name.clone(); 1024],
                max_players: 1024,
                fingerprint: "ab".repeat(32),
                ..Default::default()
            };
            let body = beat_body(&id, &listing, 1234).unwrap();
            assert!(body.len() <= 32 * 1024);
            let beat: Beat = serde_json::from_str(&body).unwrap();
            assert!(crate::identity::verify(
                &id.public_hex(),
                beat.payload.as_bytes(),
                &beat.sig
            ));
            let signed: Signed = serde_json::from_str(&beat.payload).unwrap();
            let got = signed.listing;
            assert_eq!(got.occupancy(), 1024);
            assert!((200..=256).contains(&got.players.len()));
            assert_eq!(got.players, listing.players[..got.players.len()]);
            if name.starts_with('a') {
                assert_eq!(got.players.len(), 256);
            }
        }
    }

    #[test]
    fn the_icon_is_optional_both_ways() {
        // An older list's row, with nothing about an icon, and a newer
        // field this build doesn't know: both read.
        let old = r#"{"name":"a","port":1,"max_players":8,"fingerprint":"ab","version":6,"key":"k","join":"a:1","seen":0,"badge":"x"}"#;
        assert_eq!(
            serde_json::from_str::<Listed>(old).unwrap().listing.icon,
            None
        );
        // No icon: nothing sent, so an older list sees what it always did.
        let plain = Listing {
            name: "a".into(),
            ..Default::default()
        };
        assert!(!serde_json::to_string(&plain).unwrap().contains("icon"));
        let h = icon::hash(b"png");
        let with = Listing {
            icon: Some(h.clone()),
            ..plain
        };
        let back: Listing = serde_json::from_str(&serde_json::to_string(&with).unwrap()).unwrap();
        assert_eq!(back.icon, Some(h));
    }

    #[test]
    fn a_beat_is_signed_by_its_key() {
        let id = Identity::generate().unwrap();
        let listing = Listing { name: "test".into(), port: 30120, max_players: 8, fingerprint: "ab".into(), version: 6, ..Listing::default() };
        let body = beat_body(&id, &listing, 1234).unwrap();
        let beat: Beat = serde_json::from_str(&body).unwrap();
        assert!(crate::identity::verify(&id.public_hex(), beat.payload.as_bytes(), &beat.sig));
        let signed: Signed = serde_json::from_str(&beat.payload).unwrap();
        assert_eq!((signed.listing, signed.key, signed.time), (listing, id.public_hex(), 1234));
        assert!(!crate::identity::verify(&id.public_hex(), b"something else", &beat.sig));
    }
}
