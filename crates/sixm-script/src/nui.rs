//! Hash-covered UI manifest and strictly local assets in the existing FasterMP bundle.
use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const INDEX: &str = ".sixm-nui-v1";
pub const MAX_FILES: usize = 512;
/// Of the bundle, where a binary file is a third bigger than itself.
pub const MAX_BYTES: usize = 6 * 1024 * 1024;
pub const MAX_MESSAGE: usize = 32 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    page: String,
    assets: BTreeMap<String, bool>,
}

pub fn mime_for(path: &str) -> Option<&'static str> {
    Some(
        match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "html" | "htm" => "text/html; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "js" | "mjs" => "text/javascript; charset=utf-8",
            "json" => "application/json",
            "txt" => "text/plain; charset=utf-8",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "ico" => "image/x-icon",
            "woff" => "font/woff",
            "woff2" => "font/woff2",
            "ttf" => "font/ttf",
            "otf" => "font/otf",
            "wav" => "audio/wav",
            "ogg" => "audio/ogg",
            "mp3" => "audio/mpeg",
            "webm" => "video/webm",
            "mp4" => "video/mp4",
            _ => return None,
        },
    )
}
pub fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 240
        && path.split('/').all(|s| {
            !s.is_empty()
                && !s.starts_with('.')
                && !s.ends_with('.')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
                && !matches!(
                    s.split('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_uppercase()
                        .as_str(),
                    "CON"
                        | "AUX"
                        | "PRN"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
        && mime_for(path).is_some()
}

pub fn valid_callback(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && s != "."
        && s != ".."
}

fn check_paths(page: &str, paths: impl Iterator<Item = String>) -> Result<(), String> {
    if mime_for(page) != Some("text/html; charset=utf-8") || !valid_path(page) {
        return Err("NUI ui_page must be a local HTML file".into());
    }
    let mut seen = BTreeSet::new();
    let mut has_page = false;
    for p in paths {
        if !valid_path(&p) || !seen.insert(p.to_ascii_lowercase()) || seen.len() > MAX_FILES {
            return Err("NUI contains an unsupported, duplicate or excessive asset path".into());
        }
        has_page |= p == page;
    }
    if !has_page {
        return Err("NUI page is missing from assets".into());
    }
    Ok(())
}

/// Builds an allowlist separate from client scripts. Binary assets are base64 only inside the bundle.
pub fn package(
    page: &str,
    assets: BTreeMap<String, Vec<u8>>,
    files: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    check_paths(page, assets.keys().cloned())?;
    let mut metadata = Metadata {
        page: page.into(),
        assets: BTreeMap::new(),
    };
    let mut size = 0usize;
    // Match the receiver's ASCII case rules. Stage the result so an error
    // leaves the caller's original client scripts intact.
    if files.keys().any(|path| path.eq_ignore_ascii_case(INDEX)) {
        return Err("reserved NUI metadata filename".into());
    }
    let mut staged = BTreeMap::new();
    for (p, bytes) in assets {
        if files.keys().any(|path| path.eq_ignore_ascii_case(&p)) {
            return Err("a UI asset cannot also be a script".into());
        }
        let (wire, binary) = match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(e) => (BASE64.encode(e.as_bytes()), true),
        };
        size = size.saturating_add(wire.len() + p.len());
        if size > MAX_BYTES {
            return Err("NUI asset limit exceeded".into());
        }
        metadata.assets.insert(p.clone(), binary);
        staged.insert(p, wire);
    }
    staged.insert(
        INDEX.into(),
        serde_json::to_string(&metadata).map_err(|e| e.to_string())?,
    );
    files.append(&mut staged);
    Ok(())
}

pub type Mount = (String, BTreeMap<String, Vec<u8>>);
pub fn unpack(
    files: &BTreeMap<String, String>,
    scripts: &[String],
) -> Result<Option<Mount>, String> {
    let Some(meta) = files.get(INDEX) else {
        return Ok(None);
    };
    if meta.len() > 160 * 1024 {
        return Err("excessive NUI index".into());
    }
    let meta: Metadata = serde_json::from_str(meta).map_err(|_| "invalid NUI index")?;
    check_paths(&meta.page, meta.assets.keys().cloned())?;
    let mut assets = BTreeMap::new();
    let mut size = 0usize;
    for (p, binary) in meta.assets {
        if scripts.iter().any(|s| s.eq_ignore_ascii_case(&p)) {
            return Err("NUI asset is a script".into());
        }
        let wire = files.get(&p).ok_or("missing NUI asset")?;
        size = size.saturating_add(wire.len() + p.len());
        if size > MAX_BYTES {
            return Err("NUI asset limit exceeded".into());
        }
        let bytes = if binary {
            BASE64
                .decode(wire.as_bytes())
                .map_err(|_| "invalid NUI binary")?
        } else {
            wire.as_bytes().to_vec()
        };
        assets.insert(p, bytes);
    }
    Ok(Some((meta.page, assets)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_declared_assets_are_exposed() {
        let mut files = BTreeMap::from([("client.luau".into(), "no".into())]);
        let assets = BTreeMap::from([
            ("ui/index.html".into(), b"hello".to_vec()),
            ("img.png".into(), vec![255, 0, 1]),
        ]);
        package("ui/index.html", assets.clone(), &mut files).unwrap();
        assert_eq!(
            unpack(&files, &["client.luau".into()]).unwrap().unwrap(),
            ("ui/index.html".into(), assets)
        );
        assert!(unpack(&files, &["UI/INDEX.HTML".into()]).is_err());
    }
    #[test]
    fn package_preserves_scripts_on_error_and_can_retry() {
        let mut files = BTreeMap::from([("ui/z.js".to_owned(), "existing".to_owned())]);
        let original = files.clone();
        for path in ["ui/z.js", "UI/Z.JS"] {
            let assets = BTreeMap::from([
                ("ui/index.html".to_owned(), b"hello".to_vec()),
                (path.to_owned(), vec![]),
            ]);
            assert!(package("ui/index.html", assets, &mut files).is_err());
            assert_eq!(files, original);
        }
        let assets = BTreeMap::from([("ui/index.html".to_owned(), b"hello".to_vec())]);
        package("ui/index.html", assets.clone(), &mut files).unwrap();
        assert_eq!(files["ui/z.js"], "existing");
        assert_eq!(
            unpack(&files, &["ui/z.js".into()]).unwrap().unwrap().1,
            assets
        );
    }

    #[test]
    fn external_or_ambiguous_paths_are_rejected() {
        for p in [
            "../x.js",
            "a//b.js",
            "con.js",
            "c:/a.js",
            "%2f.js",
            "https://host/a.html",
            "a\\b.js",
            "client.luau",
            "a?.js",
            ".x.js",
        ] {
            assert!(!valid_path(p), "{p}")
        }
        let a = BTreeMap::from([("a.html".into(), vec![]), ("A.html".into(), vec![])]);
        assert!(package("a.html", a, &mut BTreeMap::new()).is_err());
    }
}

/// Convert untrusted resource data without letting repeated table references expand
/// without bound. Count visits and bytes before cloning strings or recursing.
pub fn message(value: mlua::Value) -> mlua::Result<serde_json::Value> {
    use mlua::Value as V;
    use serde_json::{Map, Value as J};
    fn convert(v: V, depth: usize, left: &mut usize, nodes: &mut usize) -> mlua::Result<J> {
        fn take(left: &mut usize, n: usize) -> mlua::Result<()> {
            *left = left
                .checked_sub(n)
                .ok_or_else(|| mlua::Error::runtime("NUI message exceeds limit"))?;
            Ok(())
        }
        take(nodes, 1)?;
        take(left, 1)?;
        if depth > 32 {
            return Err(mlua::Error::runtime("NUI message nesting exceeds limit"));
        }
        Ok(match v {
            V::Nil => J::Null,
            v if v.is_null() => J::Null,
            V::Boolean(b) => J::Bool(b),
            V::Integer(i) => J::from(i),
            V::Number(n) if n.is_finite() => J::from(n),
            V::String(s) => {
                take(left, s.as_bytes().len())?;
                J::String(s.to_str()?.to_string())
            }
            V::Table(t) => {
                let mut obj = Map::new();
                let mut arr = BTreeMap::new();
                for pair in t.pairs::<V, V>() {
                    let (k, v) = pair?;
                    match k {
                        V::String(s) if arr.is_empty() => {
                            take(left, s.as_bytes().len())?;
                            obj.insert(
                                s.to_str()?.to_string(),
                                convert(v, depth + 1, left, nodes)?,
                            );
                        }
                        V::Integer(i) if i > 0 && i <= 8192 && obj.is_empty() => {
                            arr.insert(i, convert(v, depth + 1, left, nodes)?);
                        }
                        _ => {
                            return Err(mlua::Error::runtime(
                                "NUI tables need string keys or consecutive array indices",
                            ));
                        }
                    }
                }
                if arr.is_empty() {
                    J::Object(obj)
                } else if arr.keys().copied().eq(1..=arr.len() as _) {
                    J::Array(arr.into_values().collect())
                } else {
                    return Err(mlua::Error::runtime("sparse NUI array"));
                }
            }
            _ => return Err(mlua::Error::runtime("NUI expects a JSON-compatible value")),
        })
    }
    let mut left = MAX_MESSAGE;
    let mut nodes = 8192;
    let data = convert(value, 0, &mut left, &mut nodes)?;
    if serde_json::to_vec(&data)
        .map_err(mlua::Error::external)?
        .len()
        > MAX_MESSAGE
    {
        return Err(mlua::Error::runtime("NUI JSON exceeds limit"));
    }
    Ok(data)
}

#[cfg(test)]
mod callback_tests {
    use super::*;
    use crate::{Json, Limits, Vm};
    use std::{cell::RefCell, rc::Rc};
    #[test]
    fn callbacks_are_scoped_once_and_can_reply_later() {
        let a = Vm::new("room-a", Limits::CLIENT, |_| {}).unwrap();
        let b = Vm::new("room-b", Limits::CLIENT, |_| {}).unwrap();
        a.enable_nui_callbacks().unwrap();
        b.enable_nui_callbacks().unwrap();
        a.load(
            "client.luau",
            r#"RegisterNUICallback("save", function(data,cb)
            later=function() cb({name=data.name}); assert(not pcall(cb, {})) end
        end)"#,
        )
        .unwrap();
        let response = Rc::new(RefCell::new(Vec::new()));
        let got = response.clone();
        let data = serde_json::json!({"name":"troid"});
        a.dispatch_nui("save", &data, move |v| got.borrow_mut().push(v))
            .unwrap();
        assert!(response.borrow().is_empty());
        a.load("finish", "later()").unwrap();
        assert_eq!(*response.borrow(), vec![Ok(data.clone())]);
        assert!(b.dispatch_nui("save", &Json::Null, |_| {}).is_err());
        assert!(a.dispatch_nui("../save", &Json::Null, |_| {}).is_err());
    }
    #[test]
    fn cycles_and_sparse_arrays_fail_without_hanging() {
        let vm = Vm::new("r", Limits::CLIENT, |_| {}).unwrap();
        vm.function("", "send", |_, v: mlua::Value| message(v).map(|_| ()))
            .unwrap();
        vm.load("check","send({}); send({'one','two'}); local t={}; t.self=t; assert(not pcall(send,t)); assert(not pcall(send,{[99]=7})); assert(not pcall(send,string.rep('a',65537)))").unwrap();
    }
    #[test]
    fn nui_deadline_does_not_poison_the_next_call() {
        let vm = Vm::new("slow", Limits::CLIENT, |_| {}).unwrap();
        vm.enable_nui_callbacks().unwrap();
        vm.load("demo", "RegisterNUICallback('slow', function() while true do end end)").unwrap();
        assert!(vm.dispatch_nui("slow",&Json::Null,|_|{}).unwrap_err().contains("time budget"));
        assert_eq!(vm.eval("return 42").unwrap(), Json::from(42));
    }

}
