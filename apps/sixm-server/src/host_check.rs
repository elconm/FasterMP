//! Read-only host diagnostics. No startup helpers, name resolution or resource VM.
use super::{Args, World, config, reach, set_time, split_public, weather_hash};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: u64 = 128 * 1024;

fn bounded(input: impl Read) -> io::Result<String> {
    let mut text = String::new();
    input.take(LIMIT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

// Trusted local working directory. Don't follow configured absolute paths,
// parent references, symlinks, junctions or non-regular files.
fn local(path: &Path) -> io::Result<String> {
    let mut here = PathBuf::new();
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        if part == Component::CurDir {
            continue;
        }
        let Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        if name.to_string_lossy().contains(':') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(windows)]
        {
            let upper = name.to_string_lossy().to_ascii_uppercase();
            let stem = upper.split('.').next().unwrap_or_default().trim_end();
            if matches!(stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
                || stem.starts_with("COM") && stem.chars().count() == 4
                || stem.starts_with("LPT") && stem.chars().count() == 4
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
        }
        here.push(name);
        let meta = std::fs::symlink_metadata(&here)?;
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let regular = if parts.peek().is_some() { meta.is_dir() } else { meta.is_file() };
        if !regular {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    bounded(std::fs::File::open(here)?)
}

fn parse(text: &str) -> Result<config::Config, String> {
    toml::from_str(text).map_err(|e| {
        let at = e.span().map(|span| {
            let line = 1 + text.bytes().take(span.start).filter(|b| *b == b'\n').count();
            format!(" near line {line}")
        }).unwrap_or_default();
        format!("broken: settings{at}; check spelling, types and quotes")
    })
}

fn settings(path: &Path, explicit: bool) -> Result<Option<config::Config>, String> {
    match local(path) {
        Ok(text) => parse(&text).map(Some),
        Err(e) if !explicit && e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err("broken: requested settings missing; check --config".into()),
        Err(_) => Err("look at this: settings unreadable here; check a local relative UTF-8 file up to 128 KiB".into()),
    }
}

// Mirror config::init without calling it (it writes). Compare only known files.
macro_rules! bundled {
    ($($name:literal),* $(,)?) => { &[$(($name, include_str!(concat!("../resources/", $name)))),*] };
}
const FILES: &[(&str, &str)] = bundled![
    "bug/resource.toml", "bug/server.luau",
    "car/resource.toml", "car/server.luau",
    "car-tools/resource.toml", "car-tools/server.luau", "car-tools/client.luau",
    "chat/resource.toml", "chat/server.luau", "chat/client.luau", "chat/ui/index.html", "chat/ui/menu.css", "chat/ui/chat.css", "chat/ui/chat.js",
    "crash/resource.toml", "crash/server.luau",
    "flight/resource.toml", "flight/server.luau",
    "god/resource.toml", "god/server.luau", "god/client.luau",
    "moderation/resource.toml", "moderation/client.luau", "moderation/server.luau",
    "peds/resource.toml", "peds/server.luau", "peds/menu.luau", "peds/client.luau", "peds/peds.txt", "peds/vehicles.txt", "peds/ui/index.html", "peds/ui/menu.css", "peds/ui/menu.js",
    "playerblips/resource.toml", "playerblips/client.luau",
    "README.md",
    "roster/resource.toml", "roster/client.luau", "roster/server.luau", "roster/ui/index.html", "roster/ui/roster.css", "roster/ui/roster.js",
    "save/resource.toml", "save/server.luau", "save/client.luau",
    "stats/resource.toml", "stats/server.luau",
    "traffic/resource.toml", "traffic/server.luau",
    "voice/resource.toml", "voice/server.luau", "voice/client.luau",
    "waypoint/resource.toml", "waypoint/server.luau", "waypoint/client.luau",
    "weapons/resource.toml", "weapons/server.luau", "weapons/client.luau", "weapons/weapons.txt",
];

fn resources(dir: &Path) {
    let (mut missing, mut changed, mut skipped) = (0, 0, 0);
    for &(file, default) in FILES {
        match local(&dir.join(file)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => missing += 1,
            Err(_) => skipped += 1,
            Ok(text) if text.lines().ne(default.lines()) => changed += 1,
            Ok(_) => {}
        }
    }
    if (missing, changed, skipped) == (0, 0, 0) {
        println!("fine: bundled files match; use resources to check what started");
    } else {
        println!("look at this: bundled files missing {missing}, different {changed}, unchecked {skipped}; compare with init in an empty folder, keep your edits");
    }
}

fn port(bind: &str, probe: impl FnOnce(std::net::SocketAddr) -> io::Result<()>) -> String {
    let default = larp_net::proto::DEFAULT_PORT;
    let Ok(addr) = bind.parse::<std::net::SocketAddr>().or_else(|_| format!("{bind}:{default}").parse()) else {
        return "look at this: use a numeric bind for the UDP check; no name lookup performed".into();
    };
    let n = addr.port();
    if n == 0 {
        return "look at this: automatic port; type check after start for the chosen UDP port".into();
    }
    let result = match probe(addr) {
        Ok(()) => format!("fine: UDP {n} bound and released; not reserved or tested from outside"),
        Err(e) if e.kind() == io::ErrorKind::AddrInUse =>
            format!("look at this: UDP {n} in use; choose another port or verify the actual one after start"),
        Err(_) => format!("look at this: cannot bind UDP {n}; check the local interface, port and permissions"),
    };
    if addr.ip().is_loopback() {
        format!("{result}\nlook at this: bind is local to this PC; check bind for friends")
    } else { result }
}

#[cfg(windows)]
fn policy() -> Option<i32> {
    use std::{os::windows::process::CommandExt, process::{Command, Stdio}, time::{Duration, Instant}};
    // INetFwPolicy2, read only. Pass the path as data, never as script text.
    const QUERY: &str = r#"
$ErrorActionPreference = 'Stop'
$fw = New-Object -ComObject HNetCfg.FwPolicy2
$profiles = $fw.CurrentProfileTypes -band 7
if (!$profiles) { exit 1 }
$on = 0
foreach ($p in 1,2,4) {
    if ($profiles -band $p) {
        $enabled = $fw.FirewallEnabled($p)
        if ($null -eq $enabled) { exit 1 }
        if ($enabled) { $on += $p }
    }
}
$code = if (!$on) { 40 } elseif ($on -eq $profiles) { 42 } else { 44 }
foreach ($rule in $fw.Rules) {
    if ($rule.ApplicationName -and [Environment]::ExpandEnvironmentVariables($rule.ApplicationName) -eq $env:SIXM_CHECK_EXE) {
        exit ($code + 1)
    }
}
exit $code
"#;
    let path = PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    if !path.is_absolute() { return None; }
    let mut child = Command::new(path).args(["-NoProfile", "-NonInteractive", "-Command", QUERY])
        .env("SIXM_CHECK_EXE", std::env::current_exe().ok()?).creation_flags(0x08000000)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if started.elapsed() < Duration::from_secs(6) => std::thread::sleep(Duration::from_millis(50)),
            _ => { if child.kill().is_ok() { let _ = child.wait(); } return None; }
        }
    }
}

fn firewall_line(code: Option<i32>) -> String {
    let state = match code {
        Some(40 | 41) => "off on active profiles",
        Some(42 | 43) => "enabled on active profiles",
        Some(44 | 45) => "mixed across active profiles",
        _ => return "look at this: cannot read Windows Firewall here; check inbound UDP for this program on the active network".into(),
    };
    let rule = if matches!(code, Some(41 | 43 | 45)) { "a rule names" } else { "no exact rule found for" };
    format!("look at this: Windows Firewall {state}; {rule} this program; verify inbound UDP on the active network")
}

fn firewall() {
    #[cfg(windows)]
    println!("{}", firewall_line(policy()));
    #[cfg(not(windows))]
    println!("{}", firewall_line(None));
}

fn common() {

    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    if (1_767_225_600..4_102_444_800).contains(&seconds) {
        println!("fine: clock within 2026-2099 only; check automatic time sync if joins fail");
    } else {
        println!("look at this: clock outside 2026-2099; check date and time sync");
    }
}

pub fn before(mut args: Args, given: &clap::ArgMatches) {
    let explicit = given.value_source("config") == Some(clap::parser::ValueSource::CommandLine);
    common();
    firewall();
    match settings(Path::new(&args.config), explicit) {
        Err(message) => return println!("{message}"),
        Ok(None) => println!("fine: no default settings file; checking flags and defaults"),
        Ok(Some(c)) => {
            config::apply(&mut args, given, c);
            println!("fine: settings parsed; flags override file values");
        }
    }
    args.settle();
    if set_time(&mut World::default(), &args.time).is_err() {
        println!("broken: set time to HH:MM, for example 12:00");
    }
    if args.weather.as_deref().is_some_and(|w| weather_hash(w).is_err()) {
        println!("broken: check weather; try cycle");
    }
    if args.public.as_deref().is_some_and(|p| split_public(p).is_err()) {
        println!("broken: check the public address and port");
    }
    println!("{}", port(&args.bind, |a| std::net::UdpSocket::bind(a).map(drop)));
    if args.who == Some(reach::Who::Home) || args.who.is_none() {
        println!("look at this: outside introductions off; choose who friends if intended");
    } else if args.public.is_some() {
        println!("look at this: public override; verify its route separately");
    } else if args.no_open_port {
        println!("look at this: automatic router opening disabled; check introductions after start");
    } else {
        println!("look at this: router and introductions pending; type check after start");
    }
    resources(Path::new(&args.resources));
}

// Reach has no public standing accessor. Recognise only its fixed sentences;
// don't print arbitrary router replies or mistake a mapping for an outside test.
fn outside(about: &str) -> &'static str {
    if about.starts_with("who can join:") && about.contains(". Players are led to you directly;") {
        "fine: introducer reports a direct route; confirm with a friend"
    } else if about.starts_with("PEOPLE OUTSIDE YOUR HOME MAY NOT BE ABLE TO JOIN: your network is a strict one") {
        "look at this: strict network; check forwarding for the active UDP port"
    } else {
        "look at this: outside access unconfirmed; check who and any public override, then retry"
    }
}

pub fn running(reach: &reach::Reach, bound: std::net::SocketAddr, requested: u16) {
    if bound.ip().is_loopback() {
        println!("look at this: UDP {} on this PC only; check bind", bound.port());
    } else if requested != 0 && requested != bound.port() {
        println!("look at this: UDP {requested} unavailable; check forwarding for active UDP {}", bound.port());
    } else {
        println!("fine: listening on UDP {}; use this port for local rules", bound.port());
    }
    if let Some(port) = reach.outside_port() {
        println!("fine: router reported a mapping on UDP {port}; confirm outside access separately");
    } else if reach.waiting() {
        println!("look at this: awaiting router reply; retry shortly");
    } else {
        println!("look at this: no automatic mapping recorded; check who, open_port and manual forwarding");
    }
    println!("{}", outside(&reach.about()));
    common();
}

pub fn disk(path: PathBuf, explicit: bool, dir: PathBuf) {
    firewall();
    match settings(&path, explicit) {
        Ok(Some(_)) => println!("fine: settings on disk parse; restart to apply edits"),
        Ok(None) => println!("fine: optional settings absent; verify launch flags"),
        Err(message) => println!("{message}"),
    }
    resources(&dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    #[test]
    fn firewall_and_bind_reports() {
        assert!(firewall_line(Some(42)).contains("no exact"));
        assert!(firewall_line(Some(41)).contains("a rule names"));
        assert!(firewall_line(Some(45)).contains("mixed"));
        assert!(firewall_line(Some(1)).contains("cannot read"));
        assert!(firewall_line(None).contains("cannot read"));
        let host = std::net::Ipv4Addr::LOCALHOST.to_string();
        assert!(port(&host, |a| { assert_eq!(a.port(), 30120); Ok(()) }).contains("released"));
        assert!(port(&format!("{host}:55"), |a| {
            assert_eq!(a.port(), 55);
            Err(io::ErrorKind::AddrInUse.into())
        }).contains("in use"));
        assert!(port(&host, |_| Err(io::ErrorKind::PermissionDenied.into())).contains("permissions"));
        assert!(port("name", |_| unreachable!()).contains("no name lookup"));
        assert!(port(&format!("{host}:0"), |_| unreachable!()).contains("automatic"));
    }


    #[test]
    fn defaults_and_override() {
        let given = Args::command().try_get_matches_from(["server", "--time", "12:30", "check"]).unwrap();
        let mut args = Args::from_arg_matches(&given).unwrap();
        assert_eq!(args.bind.parse::<std::net::SocketAddr>().unwrap().port(), 30120);
        assert_eq!(args.resources, "resources");
        assert_eq!(args.config, "server.toml");
        config::apply(&mut args, &given, parse("time='09:00'\nwho='private'").unwrap());
        args.settle();
        assert_eq!(args.time, "12:30");
        assert_eq!(args.who, Some(reach::Who::Friends));
        assert!(args.list.is_none());
    }

    #[test]
    fn limited_and_redacted() {
        let data = vec![b'a'; LIMIT as usize + 2];
        let mut input = data.as_slice();
        assert!(bounded(&mut input).is_err());
        assert_eq!(input.len(), 1);
        assert!(bounded(&data[..LIMIT as usize]).is_ok());
        assert!(local(Path::new("../outside")).is_err());
        let error = parse("# header\nprivate_marker = 42").err().unwrap();
        assert!(error.contains("line 2"));
        assert!(!error.contains("private_marker"));
        assert!(!outside("private_marker").contains("private_marker"));
        assert!(outside("who can join: everyone. Players are led to you directly;").starts_with("fine:"));
    }
}
