//! Public, inert map data. Validation is not permission to call a native.
use super::{Manifest, Vm};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const MAX_MAPS: usize = sixm_script::content::MAX_MAPS;
const MAX_BYTES: usize = sixm_script::content::MAX_MAP_BYTES;
const MAX_ENTRIES: usize = sixm_script::content::MAX_MAP_ENTRIES;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Map {
    version: u8,
    #[serde(default)]
    objects: Vec<Object>,
    #[serde(default)]
    hide: Vec<Hide>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    model: String,
    pos: [f64; 3],
    rotation: [f64; 3],
    solid: bool,
    frozen: bool,
    distance: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hide {
    model: String,
    pos: [f64; 3],
    radius: f64,
}

fn location(model: &str, pos: [f64; 3]) -> Result<(), &'static str> {
    let hash = model.strip_prefix("0x")
        .filter(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|s| u64::from_str_radix(s, 16).ok());
    if hash.is_none_or(|h| h == 0) {
        return Err("model must be a nonzero 0x + 16 hex digit string, or a model name of this resource");
    }
    if !pos.iter().all(|v| v.abs() <= 100_000.0) {
        return Err("pos components must be within +/-100000 m");
    }
    Ok(())
}

fn validate(text: &str, remaining: usize) -> Result<usize, String> {
    let map: Map = serde_json::from_str(text).map_err(|e| e.to_string())?;
    // serde also accepts positional arrays for structs. Require named JSON
    // objects on the wire, but retain the typed parse above for duplicate keys.
    let shape: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if !shape.is_object() || ["objects", "hide"].iter().any(|key|
        shape[*key].as_array().is_some_and(|rows| rows.iter().any(|row| !row.is_object()))) {
        return Err("map and entries must be JSON objects".into());
    }
    if map.version != 1 {
        return Err("expected map version 1".into());
    }
    let count = map.objects.len() + map.hide.len();
    if count == 0 || count > remaining {
        return Err(format!("expected 1..={remaining} entries ({MAX_ENTRIES} per resource)"));
    }
    for (i, o) in map.objects.iter().enumerate() {
        let _ = (o.solid, o.frozen); // Both are required booleans; neither is applied here.
        location(&o.model, o.pos).map_err(|e| format!("objects[{i}]: {e}"))?;
        if !o.rotation.iter().all(|v| v.abs() <= 360.0) {
            return Err(format!("objects[{i}]: rotation must be within +/-360 degrees"));
        }
        if !(1.0..=1000.0).contains(&o.distance) {
            return Err(format!("objects[{i}]: distance must be 1..1000 m"));
        }
    }
    for (i, h) in map.hide.iter().enumerate() {
        location(&h.model, h.pos).map_err(|e| format!("hide[{i}]: {e}"))?;
        if !(0.1..=25.0).contains(&h.radius) {
            return Err(format!("hide[{i}]: radius must be 0.1..25 m"));
        }
    }
    Ok(count)
}

/// `text` with every entry's model that is one of `names` given its key; unchanged when none is.
/// A model that is neither a key nor one of the names is left for [`validate`] to refuse.
fn resolve(text: &str, names: &BTreeMap<String, u64>) -> Result<String, String> {
    if names.is_empty() {
        return Ok(text.to_owned());
    }
    let mut v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut changed = false;
    for list in ["objects", "hide"] {
        let Some(rows) = v.get_mut(list).and_then(|r| r.as_array_mut()) else { continue };
        for row in rows {
            let Some(model) = row.get_mut("model") else { continue };
            if let Some(key) = model.as_str().and_then(|n| names.get(n)) {
                *model = serde_json::Value::String(format!("0x{key:016x}"));
                changed = true;
            }
        }
    }
    Ok(if changed { v.to_string() } else { text.to_owned() })
}

/// The resource's map files, as every player's game gets them. `names`: the resource's model
/// names ([`super::models::load`]), which map entries may use for a model.
pub(super) fn load(dir: &Path, m: &Manifest, names: &BTreeMap<String, u64>) -> Result<BTreeMap<String, String>, String> {
    if m.maps.len() > MAX_MAPS {
        return Err(format!("at most {MAX_MAPS} maps per resource"));
    }
    // Adding maps to a server-only resource must not publish its other files.
    if !m.maps.is_empty() && m.client_scripts.is_empty() && m.ui_page.is_none() && !m.files.is_empty() {
        return Err("a maps-only client bundle cannot also declare files".into());
    }
    let mut paths = HashSet::new();
    for p in &m.maps {
        if !p.starts_with("maps/") || !p.ends_with(".map.json") || !sixm_script::nui::valid_path(p) {
            return Err(format!("expected maps/<name>.map.json, got {p:?}"));
        }
        if !paths.insert(p.to_ascii_lowercase()) || m.files.iter()
            .chain(&m.server_scripts).chain(&m.client_scripts).chain(&m.ui_page)
            .any(|s| s.replace('\\', "/").eq_ignore_ascii_case(p)) {
            return Err(format!("{p}: duplicate map or already declared elsewhere"));
        }
    }
    let mut files = BTreeMap::new();
    let mut remaining = MAX_BYTES;
    let mut entries = MAX_ENTRIES;
    for p in &m.maps {
        let bytes = super::bounded_file(dir, p, remaining, "maps exceed 4 MiB per resource")
            .map_err(|e| format!("{p}: {e}"))?;
        remaining -= bytes.len();
        let text = String::from_utf8(bytes).map_err(|e| format!("{p}: {e}"))?;
        let text = resolve(&text, names).map_err(|e| format!("{p}: {e}"))?;
        entries -= validate(&text, entries).map_err(|e| format!("{p}: {e}"))?;
        files.insert(p.clone(), text);
    }
    if files.values().map(String::len).sum::<usize>() > MAX_BYTES {
        return Err(format!("maps exceed {} KiB per resource once model names are keys", MAX_BYTES / 1024));
    }
    Ok(files)
}

// Bind only the bytes validated for this resource, never a filesystem lookup.
pub(super) fn bind(vm: &Vm, m: &Manifest, files: &BTreeMap<String, String>) -> Result<(), String> {
    if m.maps.is_empty() {
        return Ok(());
    }
    let maps: BTreeMap<_, _> = m.maps.iter().map(|p| (p.clone(), files[p].clone())).collect();
    vm.function("maps", "read", move |_, path: String| Ok(maps.get(&path).cloned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str = r#"{"version":1,
        "objects":[{"model":"0xffffffffffffffff","pos":[1,2,3],"rotation":[0,0,90],
                    "distance":150,"solid":true,"frozen":false}],
        "hide":[{"model":"0x0000000000000001","pos":[1,2,3],"radius":1}]}"#;

    #[test]
    fn strict_schema_and_shared_entry_budget() {
        assert_eq!(validate(DATA, 2), Ok(2));
        assert!(validate(DATA, 1).is_err());
        assert!(validate(r#"[1,[],[["0x0000000000000001",[0,0,0],1]]]"#, 1).is_err());
        for (from, to) in [
            ("ffffffffffffffff", "0000000000000000"),
            ("ffffffffffffffff", "1234"),
            ("\"0xffffffffffffffff\"", "18446744073709551615"),
            ("1,2,3", "1,2"),
            ("1,2,3", "1,2,100001"),
            ("90", "361"),
            ("150", "1e999"),
            ("150", "0"),
            ("true", "1"),
            ("false", "null"),
            ("\"radius\":1", "\"radius\":26"),
            ("\"version\":1", "\"version\":2"),
            ("\"version\":1", "\"version\":1,\"version\":1"),
            ("\"version\":1", "\"version\":1,\"script\":true"),
        ] {
            assert!(validate(&DATA.replace(from, to), MAX_ENTRIES).is_err(), "{to}");
        }
    }

    #[test]
    fn declarations_checked_before_io() {
        let path = "maps/demo.map.json";
        let mut m = Manifest { maps: vec![path.into(), "maps/Demo.map.json".into()], ..Default::default() };
        let dir = Path::new("missing");
        assert!(load(dir, &m, &BTreeMap::new()).unwrap_err().contains("duplicate"));
        m.maps.pop();
        m.files.push(path.into());
        assert!(load(dir, &m, &BTreeMap::new()).unwrap_err().contains("maps-only"));
        m.client_scripts.push("client.luau".into());
        assert!(load(dir, &m, &BTreeMap::new()).unwrap_err().contains("duplicate"));
        for p in ["../a.map.json", "maps/../a.map.json", "maps/a.json", "maps/CON.map.json"] {
            m.maps = vec![p.into()];
            assert!(load(dir, &m, &BTreeMap::new()).unwrap_err().contains("expected maps/"));
        }
        m.maps = vec![path.into(); MAX_MAPS + 1];
        assert!(load(dir, &m, &BTreeMap::new()).unwrap_err().contains("at most"));
    }

    #[test]
    fn validated_bytes_are_bundled_as_data_only() {
        let dir = std::env::temp_dir().join(format!("sixm-maps-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("maps")).unwrap();
        let p = "maps/demo.map.json";
        let m: Manifest = toml::from_str(r#"maps = ["maps/demo.map.json"]"#).unwrap();
        let build = || super::super::client_bundle("demo", &dir, &m, None, &Default::default());
        std::fs::write(dir.join(p), DATA).unwrap();
        let bundle = build().unwrap();
        assert_eq!(bundle.files[p], DATA);
        assert!(bundle.is_whole() && bundle.scripts.is_empty());
        std::fs::write(dir.join(p), "{}").unwrap();
        assert!(build().unwrap_err().contains(p));
        std::fs::write(dir.join(p), vec![b' '; MAX_BYTES + 1]).unwrap();
        assert!(build().unwrap_err().contains("4 MiB"));
        std::fs::remove_file(dir.join(p)).unwrap();
        std::fs::remove_dir(dir.join("maps")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn model_names_become_keys() {
        let names = BTreeMap::from([("my_bench".to_owned(), 0xb2u64)]);
        let text = DATA.replace("\"0xffffffffffffffff\"", "\"my_bench\"");
        let out = resolve(&text, &names).unwrap();
        assert!(out.contains("0x00000000000000b2") && !out.contains("my_bench"));
        assert!(validate(&out, MAX_ENTRIES).is_ok());
        // An unknown name stays and is refused; without names the text is untouched.
        let unknown = DATA.replace("\"0xffffffffffffffff\"", "\"other\"");
        assert!(validate(&resolve(&unknown, &names).unwrap(), MAX_ENTRIES).unwrap_err().contains("model name"));
        assert_eq!(resolve(DATA, &BTreeMap::new()).unwrap(), DATA);
    }
}
