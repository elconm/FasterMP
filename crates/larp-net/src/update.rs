//! The mod's own updates: a signed manifest beside the new `sixm.dll` on the
//! latest release. Nothing is taken that the release key did not sign, or
//! that is not newer than what runs.
//!
//! `update.json` is `{"build": N, "sha256": "<of sixm.dll>"}` and
//! `update.sig` the release key's signature of those bytes, in hex.
//!
//! The DLL is tens of megabytes. Its download has no time limit of its own:
//! it stops only when the connection is silent for [`QUIET`], and a download
//! that stopped goes on from where it was at the next try. With a folder to
//! keep things in ([`Extras::keep`]) that holds across starts of the game,
//! and a finished, checked download waits there for a game that closed
//! before it was installed ([`kept`]).

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::ResponseExt;

use crate::identity::verify;

/// Where the latest release's files are.
pub const FROM: &str = "https://github.com/traidy2222/FasterMP/releases/latest/download";
/// The GitHub repository the releases are in, under each name it has had,
/// the current one ([`FROM`]'s) first. GitHub sends a renamed repository's
/// URLs on to its new name, so a redirect from one name can end under
/// another: the FasterMP to FasterMP rename broke every downgrade, which
/// looked for the release's tag under the old name only. The old name can
/// go once no player runs build 194 or older, whose `FROM` still names it.
const REPOS: &[&str] = &["traidy2222/FasterMP", "traidy2222/sixm"];
/// The release key's public half: what signs `update.json`.
pub const RELEASE_KEY: &str = "4ff860b1fac61cad8bddc5d74929ec740df2a81506e20d71ad8309efe26e0377";
/// The largest files read.
const MOST_DLL: u64 = 64 << 20;
const MOST_TEXT: u64 = 4096;
/// The longest a small file (the manifest, the signature) may take, and the
/// longest wait for a download's first byte.
const TEXT_WITHIN: Duration = Duration::from_secs(30);
/// A download that brings nothing for this long has stopped. It is not a
/// limit on the whole download: 30 s for all of it left everyone below about
/// 7 Mbit/s without updates (the DLL was 25 MB by build 192).
const QUIET: Duration = Duration::from_secs(30);
/// How often one check goes on with a download that was cut off, while each
/// try brings more of it.
const MOST_TRIES: u32 = 8;
/// A finished download in the folder kept between starts, and the signed
/// manifest it was checked against.
const KEPT_DLL: &str = "sixm.dll";
const KEPT_MANIFEST: &str = "update.json";
const KEPT_SIG: &str = "update.sig";

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub build: u32,
    pub sha256: String,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, bytes);
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The manifest, if `key` signed it and it is newer than `have`.
pub fn newer(
    manifest: &[u8],
    signature: &str,
    key: &str,
    have: u32,
) -> Result<Option<Manifest>, String> {
    if !verify(key, manifest, signature.trim()) {
        return Err("the update is not signed with the release key".into());
    }
    let m: Manifest =
        serde_json::from_slice(manifest).map_err(|e| format!("the update's manifest: {e}"))?;
    Ok((m.build > have).then_some(m))
}

/// An ETag is a performance hint only. Never trust it for an installation.
#[derive(Clone, Debug)]
pub struct Validator {
    from: String,
    build: u32,
    tag: String,
}
pub struct Checked {
    pub asset: Option<(u32, Vec<u8>)>,
    pub validator: Option<Validator>,
}
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub retry: Duration,
}
fn error(message: impl Into<String>) -> Failure {
    Failure {
        message: message.into(),
        retry: Duration::ZERO,
    }
}

/// How far a download is, for whoever shows it: bytes so far, and in all
/// (0 while not known).
#[derive(Debug, Default)]
pub struct Progress {
    pub got: AtomicU64,
    pub total: AtomicU64,
}
impl Progress {
    pub const fn new() -> Self {
        Self { got: AtomicU64::new(0), total: AtomicU64::new(0) }
    }
    fn set(&self, got: u64, total: u64) {
        self.got.store(got, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }
}

/// What a check may use beside the network.
#[derive(Clone, Copy, Default)]
pub struct Extras<'a> {
    /// A folder of the updater's own. An unfinished download waits there for
    /// the next try, a finished one for the next start of the game.
    pub keep: Option<&'a Path>,
    /// Receipts survive changes of the server-pinned client download.
    pub host_receipts: Option<&'a Path>,
    pub progress: Option<&'a Progress>,
}

/// Where a download's bytes go: a file that outlives a failed try, or memory.
enum Sink {
    File(std::fs::File),
    Memory(Vec<u8>),
}
impl Sink {
    fn open(part: Option<&Path>) -> std::io::Result<Self> {
        let Some(part) = part else { return Ok(Self::Memory(Vec::new())) };
        let mut f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(part)?;
        f.seek(SeekFrom::End(0))?;
        Ok(Self::File(f))
    }
    fn len(&self) -> u64 {
        match self {
            Self::File(f) => f.metadata().map_or(0, |m| m.len()),
            Self::Memory(v) => v.len() as u64,
        }
    }
    fn clear(&mut self) -> std::io::Result<()> {
        match self {
            Self::File(f) => {
                f.set_len(0)?;
                f.seek(SeekFrom::Start(0)).map(|_| ())
            }
            Self::Memory(v) => {
                v.clear();
                Ok(())
            }
        }
    }
    fn add(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        match self {
            Self::File(f) => f.write_all(bytes),
            Self::Memory(v) => {
                v.extend_from_slice(bytes);
                Ok(())
            }
        }
    }
    fn all(self) -> std::io::Result<Vec<u8>> {
        match self {
            Self::File(mut f) => {
                let mut all = Vec::new();
                f.seek(SeekFrom::Start(0))?;
                f.read_to_end(&mut all)?;
                Ok(all)
            }
            Self::Memory(v) => Ok(v),
        }
    }
}

/// The first byte a `206` answer carries (`Content-Range: bytes 100-199/200`).
fn range_start(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    let range = response.headers().get("content-range")?.to_str().ok()?;
    range.trim().strip_prefix("bytes ")?.split('-').next()?.trim().parse().ok()
}

/// `url`, whole, of `most` bytes at most. What `part` already holds is not
/// asked for again, and a download cut off goes on from there, in this call
/// while each try brings more and in the next call after that. Silence for
/// `limits.quiet` ends a try; the whole has no time limit.
fn download(
    agent: &ureq::Agent,
    url: &str,
    name: &str,
    most: u64,
    part: Option<&Path>,
    progress: Option<&Progress>,
    limits: Limits,
) -> Result<Vec<u8>, Failure> {
    let disk = |e: std::io::Error| error(format!("{name}: the download could not be kept ({e})"));
    let mut sink = Sink::open(part).map_err(disk)?;
    if sink.len() > most {
        sink.clear().map_err(disk)?;
    }
    let mut tries = 0;
    loop {
        let at = sink.len();
        let mut req = agent
            .get(url)
            .config()
            .timeout_global(None)
            .timeout_connect(Some(limits.text))
            .timeout_recv_response(Some(limits.text))
            .timeout_per_read(Some(limits.quiet))
            .build();
        if at > 0 {
            req = req.header("Range", format!("bytes={at}-"));
        }
        let mut res = req.call().map_err(|e| error(format!("{name}: {e}")))?;
        let status = res.status().as_u16();
        if !(status == 206 && at > 0 && range_start(&res) == Some(at)) {
            // Not the rest of what is here: what is here is no use.
            if at > 0 && (status == 206 || status == 416) {
                sink.clear().map_err(disk)?;
                continue;
            }
            if status != 200 {
                return Err(http_error(name, &res));
            }
            if at > 0 {
                sink.clear().map_err(disk)?;
            }
        }
        let start = sink.len();
        let total = res.body().content_length().map(|n| start.saturating_add(n));
        if total.is_some_and(|t| t > most) {
            return Err(error(format!("{name}: larger than {most} bytes")));
        }
        if let Some(p) = progress {
            p.set(start, total.unwrap_or(0));
        }
        let mut body = res.body_mut().with_config().limit(most - start).reader();
        let mut block = vec![0u8; 64 << 10];
        let cut = loop {
            match body.read(&mut block) {
                Ok(0) => break None,
                Ok(n) => {
                    sink.add(&block[..n]).map_err(disk)?;
                    if let Some(p) = progress {
                        p.got.fetch_add(n as u64, Ordering::Relaxed);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => break Some(e.to_string()),
            }
        };
        let now = sink.len();
        if cut.is_none() && total.is_none_or(|t| now == t) {
            return sink.all().map_err(disk);
        }
        tries += 1;
        if now > start && tries < MOST_TRIES {
            continue;
        }
        let why = cut.unwrap_or_else(|| "the connection closed early".into());
        let of = total.map_or(String::new(), |t| format!(" of {t}"));
        let kept = if part.is_some() { "; the next try goes on from there" } else { "" };
        return Err(error(format!("{name}: {why} after {now}{of} bytes{kept}")));
    }
}

fn read_most(file: &Path, most: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(file).and_then(|f| f.take(most + 1).read_to_end(&mut bytes)).ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// Where the download of `build`'s DLL waits while unfinished.
fn part_file(dir: &Path, build: u32, sha256: &str) -> std::path::PathBuf {
    let short: String = sha256.chars().filter(char::is_ascii_hexdigit).take(16).collect();
    dir.join(format!("sixm-{build}-{short}.part"))
}

/// The build an unfinished download in the kept folder is of.
fn part_build(file: &Path) -> Option<u32> {
    let name = file.file_name()?.to_str()?;
    name.strip_suffix(".part")?.strip_prefix("sixm-")?.split('-').next()?.parse().ok()
}

/// Removes the unfinished downloads in `dir` that `keep` does not want.
fn drop_parts(dir: &Path, keep: impl Fn(&Path) -> bool) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let file = entry.path();
        if file.extension().is_some_and(|x| x == "part") && !keep(&file) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Forgets the finished download kept in `dir`.
pub fn forget(dir: &Path) {
    for name in [KEPT_DLL, KEPT_MANIFEST, KEPT_SIG] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// The finished download an earlier run kept in `dir`, if the release key
/// signed it, it is newer than `running` and its bytes are still the signed
/// ones. Anything else there is removed, with unfinished downloads of builds
/// that are no longer news. Nothing from this folder is trusted unchecked: it
/// is as writable as any other.
pub fn kept(dir: &Path, key: &str, running: u32) -> Option<(u32, Vec<u8>)> {
    kept_with_receipt(dir, key, running, None)
}

fn kept_with_receipt(dir: &Path, key: &str, running: u32, receipts: Option<&Path>) -> Option<(u32, Vec<u8>)> {
    let found = (|| {
        let manifest = read_most(&dir.join(KEPT_MANIFEST), MOST_TEXT)?;
        let signature = String::from_utf8(read_most(&dir.join(KEPT_SIG), MOST_TEXT)?).ok()?;
        let m = newer(&manifest, &signature, key, running).ok()??;
        let dll = read_most(&dir.join(KEPT_DLL), MOST_DLL)?;
        if sha256_hex(&dll) != m.sha256 { return None; }
        crate::host_release::remember(receipts, &manifest, &signature);
        Some((m.build, dll))
    })();
    if found.is_none() {
        forget(dir);
    }
    drop_parts(dir, |part| part_build(part).is_some_and(|b| b > running));
    found
}

/// Keeps a checked download in `dir` for the next start: the signed bytes
/// first, the DLL (the finished `part`, or `dll` written out) last, so that
/// what [`kept`] finds half done fails its check.
fn keep_finished(dir: &Path, manifest: &[u8], signature: &str, part: &Path, dll: &[u8]) {
    let _ = std::fs::remove_file(dir.join(KEPT_DLL));
    let wrote = std::fs::write(dir.join(KEPT_MANIFEST), manifest).and_then(|()| std::fs::write(dir.join(KEPT_SIG), signature));
    if wrote.is_err() {
        return forget(dir);
    }
    if std::fs::rename(part, dir.join(KEPT_DLL)).is_err() && std::fs::write(dir.join(KEPT_DLL), dll).is_err() {
        forget(dir);
    }
    let _ = std::fs::remove_file(part);
}
fn http_error(name: &str, response: &ureq::http::Response<ureq::Body>) -> Failure {
    let status = response.status().as_u16();
    let get = |field: &str| response.headers().get(field).and_then(|v| v.to_str().ok());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let wait = get("Retry-After")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let rate = status == 429 || status == 403;
    let reset = if rate {
        get("x-ratelimit-reset")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            .saturating_sub(now)
    } else {
        0
    };
    Failure {
        message: format!("{name}: HTTP {status}"),
        retry: Duration::from_secs(wait.max(reset).max(if rate { 900 } else { 0 })),
    }
}
/// Only the fixed canonical alias may pin to a tagged release. The signature
/// and DLL hash are still verified even when a tag was found in redirects.
fn tagged_release(uri: &ureq::http::Uri) -> Option<String> {
    let (root, tag) = tag_in(std::slice::from_ref(uri), &tag_roots(FROM))?;
    Some(format!("{root}{tag}"))
}
/// Limit how long a normal request can reuse an old latest-release redirect.
/// Use a shared time bucket, not a unique URL per player, and keep conditional
/// requests and explicit rate limits. Custom sources are left untouched.
fn manifest_url(from: &str, epoch: u64) -> String {
    if from == FROM { format!("{from}/update.json?release_check={}", epoch / 20) }
    else { format!("{from}/update.json") }
}

pub fn check(
    from: &str,
    key: &str,
    have: u32,
    prior: Option<&Validator>,
) -> Result<Checked, Failure> {
    check_with(from, key, have, prior, Extras::default())
}

/// The first check of a run of the game, which may find a finished download
/// an earlier run kept ([`kept`]). The release is still asked: a newer build
/// than the kept one is taken instead, and a release that no longer offers
/// anything newer than `running` (a build withdrawn) drops the kept one.
/// Only when the release cannot be reached is the kept download enough.
pub fn first_check(from: &str, key: &str, running: u32, extras: Extras) -> Result<Checked, Failure> {
    let before = extras.keep.and_then(|dir| kept_with_receipt(dir, key, running, extras.host_receipts));
    match check_with(from, key, running, None, extras) {
        Ok(found) => {
            if found.asset.is_none()
                && before.is_some()
                && let Some(dir) = extras.keep
            {
                forget(dir);
            }
            Ok(found)
        }
        Err(_) if before.is_some() => Ok(Checked { asset: before, validator: None }),
        Err(e) => Err(e),
    }
}

pub fn check_with(
    from: &str,
    key: &str,
    have: u32,
    prior: Option<&Validator>,
    extras: Extras,
) -> Result<Checked, Failure> {
    check_within(from, key, have, prior, extras, Limits { text: TEXT_WITHIN, quiet: QUIET })
}

/// The time limits of a check: for each small file whole and a download's
/// first byte, and for silence in a download.
#[derive(Clone, Copy)]
struct Limits {
    text: Duration,
    quiet: Duration,
}

fn check_within(
    from: &str,
    key: &str,
    have: u32,
    prior: Option<&Validator>,
    extras: Extras,
    limits: Limits,
) -> Result<Checked, Failure> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(limits.text))
        .http_status_as_error(false)
        .save_redirect_history(from == FROM)
        .build()
        .into();
    let prior = prior.filter(|v| v.from == from && v.build <= have);
    let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut req = agent
        .get(manifest_url(from, epoch))
        .header("Cache-Control", "no-cache");
    if let Some(v) = prior {
        req = req.header("If-None-Match", v.tag.as_str());
    }
    let mut res = req.call().map_err(|e| error(format!("update.json: {e}")))?;
    if res.status().as_u16() == 304 && prior.is_some() {
        return Ok(Checked {
            asset: None,
            validator: prior.cloned(),
        });
    }
    if res.status().as_u16() != 200 {
        return Err(http_error("update.json", &res));
    }
    let tagged = if from == FROM {
        res.get_redirect_history().and_then(|history| history.iter().find_map(tagged_release))
    } else { None };
    // Use the manifest's tagged release for the payload. A publication
    // between lookups must not make signature and binary come from another build.
    let asset_from = tagged.as_deref().unwrap_or(from);
    let tag = res
        .headers()
        .get("etag")
        .and_then(|s| s.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .map(str::to_owned);
    let manifest = res
        .body_mut()
        .with_config()
        .limit(MOST_TEXT)
        .read_to_vec()
        .map_err(|e| error(e.to_string()))?;
    // Unauthenticated metadata can only *skip* work, never authorize a build.
    let hint: Manifest =
        serde_json::from_slice(&manifest).map_err(|e| error(format!("update manifest: {e}")))?;
    let validator = tag.map(|tag| Validator {
        from: from.to_owned(),
        build: hint.build,
        tag,
    });
    if hint.build <= have {
        return Ok(Checked {
            asset: None,
            validator,
        });
    }
    let get = |name: &str, most: u64| -> Result<Vec<u8>, Failure> {
        let mut res = agent
            .get(format!("{asset_from}/{name}"))
            .call()
            .map_err(|e| error(format!("{name}: {e}")))?;
        if res.status().as_u16() != 200 {
            return Err(http_error(name, &res));
        }
        res.body_mut()
            .with_config()
            .limit(most)
            .read_to_vec()
            .map_err(|e| error(e.to_string()))
    };
    let sig = String::from_utf8(get("update.sig", MOST_TEXT)?)
        .map_err(|_| error("invalid signature encoding"))?;
    let m = newer(&manifest, &sig, key, have)
        .map_err(error)?
        .ok_or_else(|| error("not a newer signed build"))?;
    let keep = extras.keep.filter(|dir| std::fs::create_dir_all(dir).is_ok());
    // An earlier run's finished download of this very build.
    if let Some(dir) = keep
        && let Some(dll) = read_most(&dir.join(KEPT_DLL), MOST_DLL)
        && sha256_hex(&dll) == m.sha256
    {
        crate::host_release::remember(extras.host_receipts, &manifest, &sig);
        return Ok(Checked { asset: Some((m.build, dll)), validator });
    }
    let part = keep.map(|dir| part_file(dir, m.build, &m.sha256));
    if let (Some(dir), Some(part)) = (keep, &part) {
        drop_parts(dir, |other| other == part.as_path());
    }
    let dll = download(&agent, &format!("{asset_from}/sixm.dll"), "sixm.dll", MOST_DLL, part.as_deref(), extras.progress, limits)?;
    if sha256_hex(&dll) != m.sha256 {
        // Never go on from bytes that were wrong.
        if let Some(part) = &part {
            let _ = std::fs::remove_file(part);
        }
        return Err(error("the downloaded sixm.dll is not the one signed"));
    }
    crate::host_release::remember(extras.host_receipts, &manifest, &sig);
    if let (Some(dir), Some(part)) = (keep, &part) {
        keep_finished(dir, &manifest, &sig, part, &dll);
    }
    Ok(Checked {
        asset: Some((m.build, dll)),
        validator,
    })
}
/// The most releases looked at to find the one that carries a build.
const MOST_PROBES: usize = 12;

/// Where the releases of `from` are by tag, when `from` names the latest
/// one (`.../releases/latest/download`): `.../releases/download/`.
fn tag_root(from: &str) -> Option<String> {
    from.strip_suffix("/latest/download").map(|releases| format!("{releases}/download/"))
}

/// [`tag_root`], and when `from` is the releases' repository under one of
/// its names ([`REPOS`]), the same releases under its other names: where a
/// redirect from `from` may name the latest release's tag.
fn tag_roots(from: &str) -> Vec<String> {
    let Some(root) = tag_root(from) else { return Vec::new() };
    let named = |repo: &&str| format!("https://github.com/{repo}/releases/download/");
    let mut roots = vec![root.clone()];
    if REPOS.iter().map(named).any(|r| r == root) {
        roots.extend(REPOS.iter().map(named).filter(|r| *r != root));
    }
    roots
}

/// The first release in `redirects` that is under one of `roots`: the root
/// it is under, and its tag.
fn tag_in(redirects: &[ureq::http::Uri], roots: &[String]) -> Option<(String, String)> {
    redirects.iter().find_map(|uri| {
        roots.iter().find_map(|root| Some((root.clone(), tag_under(uri, root)?)))
    })
}

/// The tag in `uri`, if it is `update.json` of a release under `root`. As
/// [`tagged_release`], for any source: nothing outside the source's own
/// releases can be named by a redirect.
fn tag_under(uri: &ureq::http::Uri, root: &str) -> Option<String> {
    if uri.query().is_some() {
        return None;
    }
    let uri = uri.to_string();
    let tag = uri.strip_prefix(root)?.strip_suffix("/update.json")?;
    (!tag.is_empty() && tag.len() <= 80 && !matches!(tag, "." | "..") && tag.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)))
        .then(|| tag.to_owned())
}

/// The manifest, if `key` signed it and it is of `build` exactly.
fn signed_exactly(manifest: &[u8], signature: &str, key: &str, build: u32) -> Result<Manifest, String> {
    if !verify(key, manifest, signature.trim()) {
        return Err("the update is not signed with the release key".into());
    }
    let m: Manifest = serde_json::from_slice(manifest).map_err(|e| format!("the update's manifest: {e}"))?;
    if m.build != build {
        return Err(format!("the release found is build {}, not {build}", m.build));
    }
    Ok(m)
}

/// `build`'s DLL, whichever release carries it: for a game whose server
/// lets in only its own build ([`crate::same_build`]), which may be an
/// older one than the game runs. Signed by the release key like any update,
/// and never older than [`crate::same_build::OLDEST`].
///
/// Releases are tagged `<series>.<n>` with `n` and the build both rising, so
/// the release is found from the latest one: first where it would be if
/// every release had raised the build by one, then step by step. Only a
/// signed manifest that names `build` is taken, whatever the tags say.
pub fn exact(from: &str, key: &str, build: u32, extras: Extras) -> Result<Vec<u8>, Failure> {
    if build < crate::same_build::OLDEST {
        return Err(error(format!("build {build} is older than FasterMP goes back to (build {})", crate::same_build::OLDEST)));
    }
    exact_within(from, key, build, extras, Limits { text: TEXT_WITHIN, quiet: QUIET })
}

fn exact_within(from: &str, key: &str, build: u32, extras: Extras, limits: Limits) -> Result<Vec<u8>, Failure> {
    let keep = extras.keep.filter(|dir| std::fs::create_dir_all(dir).is_ok());
    // What the updater already fetched and keeps, if it is this build.
    if let Some(dir) = keep
        && let Some(manifest) = read_most(&dir.join(KEPT_MANIFEST), MOST_TEXT)
        && let Some(signature) = read_most(&dir.join(KEPT_SIG), MOST_TEXT).and_then(|s| String::from_utf8(s).ok())
        && let Ok(m) = signed_exactly(&manifest, &signature, key, build)
        && let Some(dll) = read_most(&dir.join(KEPT_DLL), MOST_DLL)
        && sha256_hex(&dll) == m.sha256
    {
        crate::host_release::remember(extras.host_receipts, &manifest, &signature);
        return Ok(dll);
    }
    let roots = tag_roots(from);
    if roots.is_empty() {
        return Err(error("this update source has no releases by tag"));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(limits.text))
        .http_status_as_error(false)
        .save_redirect_history(true)
        .build()
        .into();
    let text = |url: String, name: &str| -> Result<Option<Vec<u8>>, Failure> {
        let mut res = agent.get(url).header("Cache-Control", "no-cache").call().map_err(|e| error(format!("{name}: {e}")))?;
        match res.status().as_u16() {
            200 => res.body_mut().with_config().limit(MOST_TEXT).read_to_vec().map(Some).map_err(|e| error(e.to_string())),
            404 => Ok(None),
            _ => Err(http_error(name, &res)),
        }
    };
    // The latest release: its tag from the redirect, its build from its manifest.
    let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut res = agent.get(manifest_url(from, epoch)).header("Cache-Control", "no-cache").call().map_err(|e| error(format!("update.json: {e}")))?;
    if res.status().as_u16() != 200 {
        return Err(http_error("update.json", &res));
    }
    // The releases by tag are under the name the redirect ended at.
    let (root, latest_tag) = res
        .get_redirect_history()
        .and_then(|history| tag_in(history, &roots))
        .ok_or_else(|| error("the latest release did not say its tag"))?;
    let latest = res.body_mut().with_config().limit(MOST_TEXT).read_to_vec().map_err(|e| error(e.to_string()))?;
    let newest: Manifest = serde_json::from_slice(&latest).map_err(|e| error(format!("update manifest: {e}")))?;
    let (tag, manifest) = if newest.build == build {
        (latest_tag, latest)
    } else if newest.build < build {
        return Err(error(format!("build {build} is not released (the latest is build {})", newest.build)));
    } else {
        let (series, n) = latest_tag
            .rsplit_once('.')
            .and_then(|(series, n)| Some((series, n.parse::<u32>().ok()?)))
            .ok_or_else(|| error(format!("the latest release's tag ({latest_tag}) has no number to count back from")))?;
        // `above` carries a newer build than wanted, `below` an older one.
        let (mut above, mut below) = (n, None::<u32>);
        let mut guess = n.checked_sub(newest.build - build);
        let mut found = None;
        for _ in 0..MOST_PROBES {
            let Some(g) = guess.filter(|g| *g < above && below.is_none_or(|b| *g > b)) else { break };
            let hint = text(format!("{root}{series}.{g}/update.json"), "update.json")?
                .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok().map(|m| (m.build, bytes)));
            guess = match hint {
                Some((b, bytes)) if b == build => {
                    found = Some((format!("{series}.{g}"), bytes));
                    break;
                }
                Some((b, _)) if b > build => {
                    above = g;
                    g.checked_sub(b - build)
                }
                Some(_) => {
                    below = Some(g);
                    g.checked_add(1)
                }
                // No such release (one taken down): the next one, the way we were going.
                None if below.is_some() => {
                    below = Some(g);
                    g.checked_add(1)
                }
                None => {
                    above = g;
                    g.checked_sub(1)
                }
            };
        }
        found.ok_or_else(|| error(format!("no release with build {build} was found")))?
    };
    let base = format!("{root}{tag}");
    let sig = text(format!("{base}/update.sig"), "update.sig")?.ok_or_else(|| error("update.sig: HTTP 404"))?;
    let sig = String::from_utf8(sig).map_err(|_| error("invalid signature encoding"))?;
    let m = signed_exactly(&manifest, &sig, key, build).map_err(error)?;
    let part = keep.map(|dir| part_file(dir, m.build, &m.sha256));
    if let (Some(dir), Some(part)) = (keep, &part) {
        drop_parts(dir, |other| other == part.as_path());
    }
    let dll = download(&agent, &format!("{base}/sixm.dll"), "sixm.dll", MOST_DLL, part.as_deref(), extras.progress, limits)?;
    if sha256_hex(&dll) != m.sha256 {
        if let Some(part) = &part {
            let _ = std::fs::remove_file(part);
        }
        return Err(error("the downloaded sixm.dll is not the one signed"));
    }
    crate::host_release::remember(extras.host_receipts, &manifest, &sig);
    if let (Some(dir), Some(part)) = (keep, &part) {
        keep_finished(dir, &manifest, &sig, part, &dll);
    }
    Ok(dll)
}

/// The largest server program read.
const MOST_SERVER: u64 = 128 << 20;

/// The server programs a signed manifest may also name, beside the mod's
/// DLL: `"servers": {"<release file>": "<sha256>"}`. Older readers skip the
/// field, and older manifests have none.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ServerHashes {
    #[serde(default)]
    pub servers: std::collections::BTreeMap<String, String>,
}

/// A newer server program from the latest release.
#[derive(Debug)]
pub struct ServerBinary {
    pub build: u32,
    pub bytes: Vec<u8>,
    /// Its SHA-256, as the signed manifest gives it: kept beside it to check
    /// it again before it runs.
    pub sha256: String,
    pub proof: ServerProof,
}

/// Keep the original signed bytes: a checksum in the same writable folder
/// as the program would not authenticate anything on the next start.
#[derive(Debug, Serialize, Deserialize)]
pub struct ServerProof {
    pub manifest: Vec<u8>,
    pub signature: String,
}

impl ServerProof {
    fn expected(&self, key: &str, have: u32, asset: &str) -> Result<(u32, String), String> {
        let signed = newer(&self.manifest, &self.signature, key, have)?.ok_or("not a newer signed build")?;
        let hashes: ServerHashes = serde_json::from_slice(&self.manifest).map_err(|e| e.to_string())?;
        let hash = hashes.servers.get(asset)
            .filter(|h| h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or_else(|| format!("build {} has no {asset} signed hash", signed.build))?;
        Ok((signed.build, hash.to_ascii_lowercase()))
    }

    pub fn verify_file(&self, key: &str, have: u32, asset: &str, path: &std::path::Path) -> Result<u32, String> {
        use std::io::Read;
        let (build, want) = self.expected(key, have, asset)?;
        let mut bytes = Vec::new();
        std::fs::File::open(path).and_then(|f| f.take(MOST_SERVER + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MOST_SERVER || sha256_hex(&bytes) != want {
            return Err(format!("{asset} does not match its signed hash"));
        }
        Ok(build)
    }
}

/// The release file `asset` (a server program), if the latest release is a
/// build newer than `have` that the release key signed. Its bytes must match
/// the hash the signed manifest gives it: a release that signs only the mod
/// has no server update (an unsigned checksum list would let whoever can
/// change the release files run their program on every server). Every file
/// comes from one tagged release, as the mod's update does.
pub fn server_binary(from: &str, key: &str, have: u32, asset: &str) -> Result<Option<ServerBinary>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .save_redirect_history(from == FROM)
        .build()
        .into();
    let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut res = agent.get(manifest_url(from, epoch)).header("Cache-Control", "no-cache").call().map_err(|e| format!("update.json: {e}"))?;
    if res.status().as_u16() != 200 {
        return Err(http_error("update.json", &res).message);
    }
    let tagged = if from == FROM { res.get_redirect_history().and_then(|h| h.iter().find_map(tagged_release)) } else { None };
    let asset_from = tagged.as_deref().unwrap_or(from);
    let manifest = res.body_mut().with_config().limit(MOST_TEXT).read_to_vec().map_err(|e| e.to_string())?;
    let hint: Manifest = serde_json::from_slice(&manifest).map_err(|e| format!("update manifest: {e}"))?;
    if hint.build <= have {
        return Ok(None);
    }
    let get = |name: &str, most: u64| -> Result<Vec<u8>, String> {
        let mut res = agent.get(format!("{asset_from}/{name}")).call().map_err(|e| format!("{name}: {e}"))?;
        if res.status().as_u16() != 200 {
            return Err(http_error(name, &res).message);
        }
        res.body_mut().with_config().limit(most).read_to_vec().map_err(|e| format!("{name}: {e}"))
    };
    let sig = String::from_utf8(get("update.sig", MOST_TEXT)?).map_err(|_| "invalid signature encoding".to_owned())?;
    let signed = newer(&manifest, &sig, key, have)?.ok_or("not a newer signed build")?;
    let hashes: ServerHashes = serde_json::from_slice(&manifest).unwrap_or_default();
    let want = hashes
        .servers
        .get(asset)
        .map(|h| h.to_ascii_lowercase())
        .ok_or_else(|| format!("build {} has no signed {asset} for this system", signed.build))?;
    // As the mod's DLL: no limit on the whole, only on silence, and a
    // download cut off goes on within this call.
    let limits = Limits { text: TEXT_WITHIN, quiet: QUIET };
    let bytes = download(&agent, &format!("{asset_from}/{asset}"), asset, MOST_SERVER, None, None, limits).map_err(|e| e.message)?;
    if sha256_hex(&bytes) != want {
        return Err(format!("the downloaded {asset} is not the one the release lists"));
    }
    Ok(Some(ServerBinary { build: signed.build, bytes, sha256: want, proof: ServerProof { manifest, signature: sig } }))
}

pub fn fetch(from: &str, key: &str, have: u32) -> Result<Option<(u32, Vec<u8>)>, String> {
    check(from, key, have, None)
        .map(|r| r.asset)
        .map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;
    use crate::identity::Identity;

    #[test]
    fn exact_cache_retains_only_a_verified_helper_receipt() {
        let key = Identity::generate().unwrap();
        let dir = std::env::temp_dir().join(format!("sixm-exact-receipt-{}", key.public_hex()));
        std::fs::create_dir(&dir).unwrap();
        let build = crate::same_build::OLDEST;
        let dll = b"client";
        let host = b"helper";
        let signed = serde_json::to_vec(&serde_json::json!({
            "build": build, "sha256": sha256_hex(dll), "host_sha256": sha256_hex(host)
        })).unwrap();
        let extras = Extras { keep: Some(&dir), host_receipts: Some(&dir), progress: None };
        std::fs::write(dir.join(KEPT_MANIFEST), &signed).unwrap();
        std::fs::write(dir.join(KEPT_DLL), dll).unwrap();
        std::fs::write(dir.join(KEPT_SIG), "invalid").unwrap();
        assert!(exact("offline", &key.public_hex(), build, extras).is_err());
        assert!(!crate::host_release::verified(&dir, host, &key.public_hex()));
        std::fs::write(dir.join(KEPT_SIG), key.sign_hex(&signed)).unwrap();
        assert!(exact("offline", &key.public_hex(), build + 1, extras).is_err());
        assert!(!crate::host_release::verified(&dir, host, &key.public_hex()));
        assert_eq!(exact("offline", &key.public_hex(), build, extras).unwrap(), dll);
        forget(&dir);
        assert!(crate::host_release::verified(&dir, host, &key.public_hex()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A web server for `files` on this machine; gives its address.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut asked = [0u8; 2048];
                let n = stream.read(&mut asked).unwrap();
                let asked = String::from_utf8_lossy(&asked[..n]).into_owned();
                let body = files
                    .iter()
                    .find(|(name, _)| asked.starts_with(&format!("GET /{name} ")))
                    .map(|(_, b)| b.clone());
                let status = if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let body = body.unwrap_or_default();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        at
    }

    fn release(key: &Identity, build: u32, signed_dll: &[u8], served_dll: &[u8]) -> String {
        let manifest = serde_json::to_vec(&Manifest {
            build,
            sha256: sha256_hex(signed_dll),
        })
        .unwrap();
        let signature = key.sign_hex(&manifest).into_bytes();
        serve(vec![
            ("update.json", manifest),
            ("update.sig", signature),
            ("sixm.dll", served_dll.to_vec()),
        ])
    }

    /// A release with the mod signed and, if `signed`, a server program's
    /// hash (of `listed`) in the signed manifest. Its checksum list always
    /// names the program: it must not be enough.
    fn server_release(key: &Identity, build: u32, program: &[u8], signed: bool, listed: &[u8]) -> String {
        let mut manifest = serde_json::json!({"build": build, "sha256": sha256_hex(b"dll")});
        if signed {
            manifest["servers"] = serde_json::json!({"sixm-server.exe": sha256_hex(listed)});
        }
        let manifest = serde_json::to_vec(&manifest).unwrap();
        let sums = format!("{} *sixm.dll\n{} *sixm-server.exe\n", sha256_hex(b"dll"), sha256_hex(listed));
        serve(vec![
            ("update.sig", key.sign_hex(&manifest).into_bytes()),
            ("update.json", manifest),
            ("SHA256SUMS.txt", sums.into_bytes()),
            ("sixm-server.exe", program.to_vec()),
        ])
    }

    #[test]
    fn a_server_takes_only_a_newer_build_whose_hash_is_signed() {
        let key = Identity::generate().unwrap();
        let public = key.public_hex();
        let at = server_release(&key, 9, b"server", true, b"server");
        let got = server_binary(&at, &public, 8, "sixm-server.exe").unwrap().unwrap();
        assert_eq!((got.build, got.bytes.as_slice()), (9, &b"server"[..]));
        assert_eq!(got.sha256, sha256_hex(b"server"));
        assert!(server_binary(&at, &public, 9, "sixm-server.exe").unwrap().is_none(), "not newer");
        let swapped = server_release(&key, 9, b"swapped", true, b"server");
        assert!(server_binary(&swapped, &public, 8, "sixm-server.exe").unwrap_err().contains("not the one"));
        // Listed only in the unsigned checksum list: no update.
        let unsigned = server_release(&key, 9, b"server", false, b"server");
        assert!(server_binary(&unsigned, &public, 8, "sixm-server.exe").unwrap_err().contains("no signed sixm-server.exe"));
        assert!(server_binary(&at, &public, 8, "sixm-server-linux-x86_64").unwrap_err().contains("no signed sixm-server-linux-x86_64"));
        let other = Identity::generate().unwrap();
        let forged = server_release(&other, 9, b"server", true, b"server");
        assert!(server_binary(&forged, &public, 8, "sixm-server.exe").unwrap_err().contains("not signed"));
    }

    #[test]
    fn only_the_canonical_alias_rotates_cache_keys() {
        assert_eq!(manifest_url(FROM,100),manifest_url(FROM,119));
        assert_ne!(manifest_url(FROM,119),manifest_url(FROM,120));
        assert_eq!(manifest_url("http://127.0.0.1:54321",120),"http://127.0.0.1:54321/update.json");
    }

    #[test]
    fn a_renamed_repository_still_names_the_latest_tag() {
        // What GitHub answers since the rename: the old name's latest alias
        // goes to the new name's, then to the tagged release.
        let ended = "https://github.com/traidy2222/FasterMP/releases/download/p11.199/update.json".parse().unwrap();
        for from in [FROM, "https://github.com/traidy2222/sixm/releases/latest/download"] {
            let found = tag_in(std::slice::from_ref(&ended), &tag_roots(from));
            assert_eq!(found, Some(("https://github.com/traidy2222/FasterMP/releases/download/".to_owned(), "p11.199".to_owned())), "{from}");
        }
        assert_eq!(tagged_release(&ended).as_deref(), Some("https://github.com/traidy2222/FasterMP/releases/download/p11.199"));
        assert_eq!(tag_root(FROM).as_deref(), Some("https://github.com/traidy2222/FasterMP/releases/download/"));
        // Any other source keeps only its own releases.
        assert_eq!(tag_roots("http://127.0.0.1:5000/releases/latest/download"), vec!["http://127.0.0.1:5000/releases/download/".to_owned()]);
        assert!(tag_roots("https://github.com/someone/else/releases/latest/download").iter().all(|r| !r.contains("traidy2222")));
    }

    #[test]
    fn canonical_redirect_can_pin_a_release_but_not_another_origin() {
        let good="https://github.com/traidy2222/sixm/releases/download/p11.109/update.json".parse().unwrap();
        assert_eq!(tagged_release(&good).as_deref(),Some("https://github.com/traidy2222/sixm/releases/download/p11.109"));
        for invalid in [
            "http://github.com/traidy2222/sixm/releases/download/v5/update.json",
            "https://github.com.example/traidy2222/sixm/releases/download/v5/update.json",
            "https://github.com/other/sixm/releases/download/v5/update.json",
            "https://github.com/other/FasterMP/releases/download/v5/update.json",
            "https://github.com/traidy2222/sixm/releases/download/../update.json",
            "https://github.com/traidy2222/sixm/releases/download/v5/sub/update.json",
            "https://github.com/traidy2222/sixm/releases/download/v5/update.json?q=1"
        ] {
            assert_eq!(tagged_release(&invalid.parse().unwrap()),None);
        }
    }

    #[test]
    fn takes_only_a_newer_signed_update() {
        let key = Identity::generate().unwrap();
        let public = key.public_hex();
        let good = release(&key, 5, b"new", b"new");
        assert_eq!(
            fetch(&good, &public, 4).unwrap(),
            Some((5, b"new".to_vec()))
        );
        assert_eq!(fetch(&good, &public, 5).unwrap(), None, "not newer");
        assert_eq!(fetch(&good, &public, 6).unwrap(), None, "no going back");
        let other = Identity::generate().unwrap();
        assert!(
            fetch(&release(&other, 5, b"new", b"new"), &public, 4)
                .unwrap_err()
                .contains("not signed")
        );
        assert!(
            fetch(&release(&key, 5, b"new", b"swapped"), &public, 4)
                .unwrap_err()
                .contains("not the one signed")
        );
        assert!(
            fetch(&serve(Vec::new()), &public, 4).is_err(),
            "no update files"
        );
    }

    /// How the test release answers for its DLL, try by try.
    #[derive(Clone, Copy)]
    enum Dll {
        /// All that was asked for (the rest, for a `Range`).
        Whole,
        /// So many bytes of what was asked for, then the connection closes.
        Cut(usize),
        /// So many bytes, then nothing for a while with the connection open.
        Stall(usize, Duration),
        /// Everything, whatever range was asked for.
        IgnoreRange,
        /// All that was asked for, so many bytes at a time with a pause
        /// after each: a slow connection.
        Trickle(usize, Duration),
    }

    /// A release whose `sixm.dll` answers as `plan` says, one entry a
    /// request (the last one for the rest). Gives its address and the
    /// `Range` each DLL request carried.
    fn flaky(key: &Identity, build: u32, dll: &[u8], plan: Vec<Dll>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Option<String>>>>) {
        let manifest = serde_json::to_vec(&Manifest { build, sha256: sha256_hex(dll) }).unwrap();
        let signature = key.sign_hex(&manifest).into_bytes();
        let dll = dll.to_vec();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let ranges = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = ranges.clone();
        std::thread::spawn(move || {
            let mut asked_dll = 0;
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut asked = [0u8; 2048];
                let n = stream.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..n]).to_ascii_lowercase();
                let plain = |stream: &mut std::net::TcpStream, body: &[u8]| {
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(body);
                };
                if asked.starts_with("get /update.json ") {
                    plain(&mut stream, &manifest);
                } else if asked.starts_with("get /update.sig ") {
                    plain(&mut stream, &signature);
                } else if asked.starts_with("get /sixm.dll ") {
                    let range = asked.lines().find_map(|l| l.strip_prefix("range: ")).map(|r| r.trim().to_owned());
                    seen.lock().unwrap().push(range.clone());
                    let how = plan[asked_dll.min(plan.len() - 1)];
                    asked_dll += 1;
                    let from = match (&range, how) {
                        (_, Dll::IgnoreRange) | (None, _) => 0,
                        (Some(r), _) => r.strip_prefix("bytes=").and_then(|r| r.strip_suffix('-')).and_then(|r| r.parse().ok()).unwrap(),
                    };
                    let rest = &dll[from..];
                    let head = if from > 0 {
                        format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\n", dll.len() - 1, dll.len())
                    } else {
                        "HTTP/1.1 200 OK\r\n".to_owned()
                    };
                    let _ = write!(stream, "{head}Content-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
                    match how {
                        Dll::Whole | Dll::IgnoreRange => {
                            let _ = stream.write_all(rest);
                        }
                        Dll::Cut(n) => {
                            let _ = stream.write_all(&rest[..n.min(rest.len())]);
                        }
                        Dll::Trickle(n, pause) => {
                            for piece in rest.chunks(n) {
                                if stream.write_all(piece).and_then(|()| stream.flush()).is_err() {
                                    break;
                                }
                                std::thread::sleep(pause);
                            }
                        }
                        Dll::Stall(n, wait) => {
                            let _ = stream.write_all(&rest[..n.min(rest.len())]);
                            let _ = stream.flush();
                            // Held open on its own thread: the next try must get through.
                            std::thread::spawn(move || {
                                std::thread::sleep(wait);
                                drop(stream);
                            });
                        }
                    }
                } else {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        });
        (at, ranges)
    }

    fn keep_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sixm-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A DLL large enough that a cut can fall anywhere in it.
    fn big() -> Vec<u8> {
        (0..300_000u32).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn a_download_cut_off_goes_on_from_where_it_was() {
        let key = Identity::generate().unwrap();
        let dll = big();
        // Twice cut within one check: each try brought more, so it goes on.
        let (at, ranges) = flaky(&key, 5, &dll, vec![Dll::Cut(100_000), Dll::Cut(50_000), Dll::Whole]);
        let got = check(&at, &key.public_hex(), 4, None).unwrap();
        assert_eq!(got.asset, Some((5, dll.clone())));
        let ranges = ranges.lock().unwrap().clone();
        assert_eq!(ranges, vec![None, Some("bytes=100000-".into()), Some("bytes=150000-".into())], "only the missing rest is asked for");
    }

    #[test]
    fn a_slow_download_is_not_cut_off_by_the_clock() {
        let key = Identity::generate().unwrap();
        let dll = big();
        // The limit that used to hold for the whole download (30 s for 25 MB)
        // is 500 ms here, and this download takes three times that.
        let limits = Limits { text: Duration::from_millis(500), quiet: Duration::from_millis(400) };
        let (at, ranges) = flaky(&key, 5, &dll, vec![Dll::Trickle(10_000, Duration::from_millis(50))]);
        let started = std::time::Instant::now();
        let got = check_within(&at, &key.public_hex(), 4, None, Extras::default(), limits).unwrap();
        assert_eq!(got.asset, Some((5, dll)));
        assert!(started.elapsed() > limits.text * 2, "the download was not slow enough to prove anything");
        assert_eq!(ranges.lock().unwrap().len(), 1, "in one go");
    }

    #[test]
    fn a_silent_connection_ends_the_try() {
        let key = Identity::generate().unwrap();
        let dll = big();
        let limits = Limits { text: Duration::from_secs(5), quiet: Duration::from_millis(300) };
        // Silent for far longer than that after 1000 bytes: the try ends,
        // and the next one fetches the rest.
        let (at, ranges) = flaky(&key, 5, &dll, vec![Dll::Stall(1000, Duration::from_secs(20)), Dll::Whole]);
        let started = std::time::Instant::now();
        let got = check_within(&at, &key.public_hex(), 4, None, Extras::default(), limits).unwrap();
        assert_eq!(got.asset, Some((5, dll)));
        assert!(started.elapsed() < Duration::from_secs(10), "it did not wait the silence out");
        assert_eq!(ranges.lock().unwrap()[1].as_deref(), Some("bytes=1000-"));
    }

    #[test]
    fn a_try_that_brings_nothing_fails_and_the_next_check_goes_on_from_the_kept_part() {
        let key = Identity::generate().unwrap();
        let (dll, dir) = (big(), keep_dir("part"));
        let extras = Extras { keep: Some(&dir), host_receipts: None, progress: None };
        // 70 000 bytes, then a try that brings nothing: the check fails.
        let (at, ranges) = flaky(&key, 5, &dll, vec![Dll::Cut(70_000), Dll::Cut(0), Dll::Whole]);
        let failed = check_with(&at, &key.public_hex(), 4, None, extras).err().unwrap();
        assert!(failed.message.contains("after 70000 of 300000 bytes"), "{}", failed.message);
        assert!(failed.message.contains("goes on from there"));
        assert!(kept(&dir, &key.public_hex(), 4).is_none(), "nothing finished yet");
        let part = part_file(&dir, 5, &sha256_hex(&dll));
        assert_eq!(std::fs::metadata(&part).unwrap().len(), 70_000, "the part outlives the failed check");
        // The next check (as after a restart of the game) asks for the rest only.
        let progress = Progress::new();
        let got = check_with(&at, &key.public_hex(), 4, None, Extras { keep: Some(&dir), host_receipts: None, progress: Some(&progress) }).unwrap();
        assert_eq!(got.asset, Some((5, dll.clone())));
        assert_eq!(ranges.lock().unwrap().last().unwrap().as_deref(), Some("bytes=70000-"));
        assert_eq!((progress.got.load(Ordering::Relaxed), progress.total.load(Ordering::Relaxed)), (300_000, 300_000));
        // Finished and checked: it waits for the next start, and the part is gone.
        assert!(!part.exists());
        assert_eq!(kept(&dir, &key.public_hex(), 4), Some((5, dll)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_server_without_ranges_and_a_part_of_other_bytes_start_over() {
        let key = Identity::generate().unwrap();
        let (dll, dir) = (big(), keep_dir("norange"));
        let extras = Extras { keep: Some(&dir), host_receipts: None, progress: None };
        let part = part_file(&dir, 5, &sha256_hex(&dll));
        // A part that is not the file's beginning: the whole fails its hash
        // and is dropped, never gone on from.
        std::fs::write(&part, vec![7u8; 1000]).unwrap();
        let (at, _) = flaky(&key, 5, &dll, vec![Dll::Whole]);
        let wrong = check_with(&at, &key.public_hex(), 4, None, extras).err().unwrap();
        assert!(wrong.message.contains("not the one signed"));
        assert!(!part.exists());
        // A good part, and a server that sends everything anyway.
        std::fs::write(&part, &dll[..1000]).unwrap();
        let (at, ranges) = flaky(&key, 5, &dll, vec![Dll::IgnoreRange]);
        assert_eq!(check_with(&at, &key.public_hex(), 4, None, extras).unwrap().asset, Some((5, dll)));
        assert_eq!(ranges.lock().unwrap()[0].as_deref(), Some("bytes=1000-"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_kept_download_is_checked_again_and_serves_without_the_release() {
        let key = Identity::generate().unwrap();
        let public = key.public_hex();
        let (dll, dir) = (big(), keep_dir("kept"));
        let extras = Extras { keep: Some(&dir), host_receipts: None, progress: None };
        let (at, ranges) = flaky(&key, 5, &dll, vec![Dll::Whole]);
        assert!(check_with(&at, &public, 4, None, extras).unwrap().asset.is_some());
        // The release still names it: no second download of the DLL.
        assert_eq!(first_check(&at, &public, 4, extras).unwrap().asset, Some((5, dll.clone())));
        assert_eq!(ranges.lock().unwrap().len(), 1);
        // The release out of reach: the kept one is enough.
        let nowhere = "http://127.0.0.1:1";
        assert_eq!(first_check(nowhere, &public, 4, extras).unwrap().asset, Some((5, dll.clone())));
        assert!(first_check(nowhere, &public, 4, Extras::default()).is_err(), "nothing kept, nothing found");
        // Running it already: not offered, and cleared away.
        assert!(kept(&dir, &public, 5).is_none());
        assert!(!dir.join(KEPT_DLL).exists());
        // Bytes changed on disk, or signed by someone else: refused and removed.
        assert!(check_with(&at, &public, 4, None, extras).unwrap().asset.is_some());
        std::fs::write(dir.join(KEPT_DLL), b"swapped").unwrap();
        assert!(kept(&dir, &public, 4).is_none());
        assert!(!dir.join(KEPT_MANIFEST).exists());
        assert!(check_with(&at, &public, 4, None, extras).unwrap().asset.is_some());
        assert!(kept(&dir, &Identity::generate().unwrap().public_hex(), 4).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_build_the_release_withdrew_is_not_installed_from_the_kept_folder() {
        let key = Identity::generate().unwrap();
        let public = key.public_hex();
        let (dll, dir) = (big(), keep_dir("withdrawn"));
        let extras = Extras { keep: Some(&dir), host_receipts: None, progress: None };
        let (six, _) = flaky(&key, 6, &dll, vec![Dll::Whole]);
        assert!(check_with(&six, &public, 5, None, extras).unwrap().asset.is_some());
        // Build 6 was kept; the release is back at 5, which runs.
        let (five, _) = flaky(&key, 5, b"old", vec![Dll::Whole]);
        assert!(first_check(&five, &public, 5, extras).unwrap().asset.is_none());
        assert!(kept(&dir, &public, 5).is_none(), "and it is gone from the folder");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Releases by tag, as GitHub lays them out: `latest` is where
    /// `/releases/latest/download/` redirects. Gives the source to check and
    /// each path asked for.
    fn releases(key: &Identity, latest: &'static str, all: Vec<(&'static str, u32, Vec<u8>)>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let files: Vec<(String, Vec<u8>)> = all
            .into_iter()
            .flat_map(|(tag, build, dll)| {
                let manifest = serde_json::to_vec(&Manifest { build, sha256: sha256_hex(&dll) }).unwrap();
                let signature = key.sign_hex(&manifest).into_bytes();
                let at = |name: &str| format!("/releases/download/{tag}/{name}");
                [(at("update.json"), manifest), (at("update.sig"), signature), (at("sixm.dll"), dll)]
            })
            .collect();
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (seen, origin) = (asked.clone(), at.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut head = [0u8; 2048];
                let n = stream.read(&mut head).unwrap_or(0);
                let head = String::from_utf8_lossy(&head[..n]).into_owned();
                let path = head.strip_prefix("GET ").and_then(|rest| rest.split(' ').next()).unwrap_or("").to_owned();
                seen.lock().unwrap().push(path.clone());
                if let Some(name) = path.strip_prefix("/releases/latest/download/") {
                    let _ = write!(stream, "HTTP/1.1 302 Found\r\nLocation: {origin}/releases/download/{latest}/{name}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                } else if let Some((_, body)) = files.iter().find(|(name, _)| *name == path) {
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(body);
                } else {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        });
        (format!("{at}/releases/latest/download"), asked)
    }

    const FAST: Limits = Limits { text: Duration::from_secs(10), quiet: Duration::from_secs(10) };

    #[test]
    fn one_exact_build_comes_from_the_release_that_carries_it() {
        let key = Identity::generate().unwrap();
        let public = key.public_hex();
        // Two releases of build 199, and one (t.5) that was taken down.
        let all = vec![
            ("t.2", 196, b"b196".to_vec()),
            ("t.3", 197, b"b197".to_vec()),
            ("t.4", 198, b"b198".to_vec()),
            ("t.6", 199, b"b199 first".to_vec()),
            ("t.7", 199, b"b199".to_vec()),
            ("t.8", 200, b"b200".to_vec()),
            ("t.9", 201, b"b201".to_vec()),
        ];
        let (from, asked) = releases(&key, "t.9", all);
        let get = |build| exact_within(&from, &public, build, Extras::default(), FAST);
        assert_eq!(get(201).unwrap(), b"b201", "the latest release itself");
        assert_eq!(get(200).unwrap(), b"b200", "one back");
        asked.lock().unwrap().clear();
        assert_eq!(get(198).unwrap(), b"b198", "past a release that kept its build and one taken down");
        let manifests = asked.lock().unwrap().iter().filter(|path| path.ends_with("/update.json")).count();
        assert!(manifests <= 5, "{manifests} manifests read for one build");
        assert_eq!(get(196).unwrap(), b"b196");
        assert!(matches!(get(199).unwrap().as_slice(), b"b199" | b"b199 first"), "either release of the build");
        assert!(get(202).unwrap_err().message.contains("not released"), "newer than anything released");
        assert!(get(195).unwrap_err().message.contains("no release with build 195"), "older than anything kept");
        // Never further back than the floor, whoever asks.
        let floor = crate::same_build::OLDEST;
        assert!(exact(&from, &public, floor - 1, Extras::default()).unwrap_err().message.contains("older than FasterMP goes back to"));
        // A source that is not laid out by tag has no older builds to give.
        assert!(get(200).is_ok());
        let plain = release(&key, 201, b"b201", b"b201");
        assert!(exact_within(&plain, &public, 200, Extras::default(), FAST).unwrap_err().message.contains("no releases by tag"));
    }

    #[test]
    fn an_exact_build_is_taken_only_signed_and_whole() {
        let key = Identity::generate().unwrap();
        let other = Identity::generate().unwrap();
        let all = || vec![("t.1", 199, b"b199".to_vec()), ("t.2", 200, b"b200".to_vec())];
        // Signed by someone else: not taken, though the manifest names the build.
        let (forged, _) = releases(&other, "t.2", all());
        assert!(exact_within(&forged, &key.public_hex(), 199, Extras::default(), FAST).unwrap_err().message.contains("not signed"));
        // Kept by the updater already: served from there, and checked again.
        let (from, asked) = releases(&key, "t.2", all());
        let dir = keep_dir("exact");
        let extras = || Extras { keep: Some(&dir), host_receipts: None, progress: None };
        assert_eq!(exact_within(&from, &key.public_hex(), 199, extras(), FAST).unwrap(), b"b199");
        asked.lock().unwrap().clear();
        assert_eq!(exact_within(&from, &key.public_hex(), 199, extras(), FAST).unwrap(), b"b199");
        assert!(asked.lock().unwrap().is_empty(), "the kept copy needs no request: {:?}", asked.lock().unwrap());
        std::fs::write(dir.join(KEPT_DLL), b"tampered").unwrap();
        asked.lock().unwrap().clear();
        assert_eq!(exact_within(&from, &key.public_hex(), 199, extras(), FAST).unwrap(), b"b199", "a kept copy that changed is fetched again");
        assert!(!asked.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unchanged_uses_only_manifest_and_conditional_request() {
        use std::io::{BufRead, BufReader};
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        let waiter = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for i in 0..2 {
                let (mut stream, _) = socket.accept().unwrap();
                let mut buf = BufReader::new(&stream);
                let mut all = String::new();
                loop {
                    let mut line = String::new();
                    if buf.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    all.push_str(&line);
                }
                requests.push(all.to_ascii_lowercase());
                let body = if i == 0 {
                    r#"{"build":5,"sha256":"irrelevant-no-install"}"#
                } else {
                    ""
                };
                let status = if i == 0 { "200 OK" } else { "304 Not Modified" };
                write!(stream,"HTTP/1.1 {status}\r\nETag: \"v5\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
            requests
        });
        let first = check(&url, "not needed", 5, None).unwrap();
        assert!(first.asset.is_none());
        let second = check(&url, "not needed", 5, first.validator.as_ref()).unwrap();
        assert!(second.asset.is_none());
        let requests = waiter.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|r| r.starts_with("get /update.json ")));
        assert!(!requests[0].contains("if-none-match"));
        assert!(requests[1].contains("if-none-match: \"v5\""));
    }
    #[test]
    fn rate_limit_respects_server_minimum() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        let waiter = std::thread::spawn(move || {
            let (mut s, _) = socket.accept().unwrap();
            let mut b = [0; 2048];
            let _ = s.read(&mut b);
            s.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 7200\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let e = check(&url, "none", 5, None).err().unwrap();
        assert!(e.retry >= Duration::from_secs(7200));
        waiter.join().unwrap();
    }
}
