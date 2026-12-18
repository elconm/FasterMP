//! Public, inert model data: shapes a player's game puts in place of stock ones (own models).
//! Checked here, checked again in every game before anything is used.
use super::Manifest;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const MAX_FILES: usize = sixm_script::content::MAX_MODELS;
const MAX_BYTES: usize = sixm_script::content::MAX_MODEL_BYTES;
const MAX_PARTS: usize = 64;
const MAX_CORNERS: usize = 65_535;
const MAX_FACES: usize = 131_072;
const MAX_STOCK: u32 = 16 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    version: u8,
    parts: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    part: u16,
    lod: u8,
    low: [f32; 3],
    high: [f32; 3],
    points: (u32, String),
    triangles: (u32, String),
    corners: Vec<[f32; 6]>,
    faces: Vec<[u32; 3]>,
}

fn fingerprint((len, sha): &(u32, String)) -> Result<(), &'static str> {
    if !(1..=MAX_STOCK).contains(len) || sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("points and triangles must be [length, 64 hex digit SHA-256]");
    }
    Ok(())
}

/// How far from the part's own origin a corner may be, in metres (the player's game's rule too).
const MOST_REACH: f32 = 1000.;

fn check(p: &Part) -> Result<(), &'static str> {
    if p.lod > 3 {
        return Err("lod must be 0..3");
    }
    fingerprint(&p.points)?;
    fingerprint(&p.triangles)?;
    if p.low.iter().chain(&p.high).any(|v| !v.is_finite()) || p.low.iter().zip(&p.high).any(|(l, h)| l > h) {
        return Err("low/high must be a finite box");
    }
    if !(3..=MAX_CORNERS).contains(&p.corners.len()) || !(1..=MAX_FACES).contains(&p.faces.len()) {
        return Err("expected 3..65535 corners and 1..131072 faces");
    }
    for c in &p.corners {
        // Outside the stock part's box a part goes in grown, with a box of its own (the player's
        // game fits it in place only when it is inside).
        if c.iter().any(|v| !v.is_finite()) || (0..3).any(|a| c[a].abs() > MOST_REACH) {
            return Err("every corner must be within 1000 m of the part's origin");
        }
        let n = c[3] * c[3] + c[4] * c[4] + c[5] * c[5];
        if !(0.98..=1.02).contains(&n) {
            return Err("every corner needs a unit normal");
        }
    }
    if p.faces.iter().flatten().any(|&i| i as usize >= p.corners.len()) {
        return Err("a face names a missing corner");
    }
    Ok(())
}

fn validate(text: &str) -> Result<usize, String> {
    let model: Model = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let shape: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if !shape["parts"].as_array().is_some_and(|rows| rows.iter().all(|r| r.is_object())) {
        return Err("model and parts must be JSON objects".into());
    }
    if model.version != 1 {
        return Err("expected model version 1".into());
    }
    if !(1..=MAX_PARTS).contains(&model.parts.len()) {
        return Err(format!("expected 1..={MAX_PARTS} parts"));
    }
    let mut seen = HashSet::new();
    for (i, p) in model.parts.iter().enumerate() {
        check(p).map_err(|e| format!("parts[{i}]: {e}"))?;
        if !seen.insert((p.part, p.lod)) {
            return Err(format!("parts[{i}]: part and lod listed twice"));
        }
    }
    Ok(model.parts.len())
}

pub(super) fn load(dir: &Path, m: &Manifest) -> Result<BTreeMap<String, String>, String> {
    if m.models.len() > MAX_FILES {
        return Err(format!("at most {MAX_FILES} model files per resource"));
    }
    if !m.models.is_empty() && m.client_scripts.is_empty() && m.ui_page.is_none() && !m.files.is_empty() {
        return Err("a models-only client bundle cannot also declare files".into());
    }
    let mut names = HashSet::new();
    for p in &m.models {
        if !p.starts_with("models/") || !p.ends_with(".model.json") || !sixm_script::nui::valid_path(p) {
            return Err(format!("expected models/<name>.model.json, got {p:?}"));
        }
        if !names.insert(p.to_ascii_lowercase()) || m.files.iter()
            .chain(&m.server_scripts).chain(&m.client_scripts).chain(&m.ui_page).chain(&m.maps)
            .any(|s| s.replace('\\', "/").eq_ignore_ascii_case(p)) {
            return Err(format!("{p}: duplicate model or already declared elsewhere"));
        }
    }
    let mut files = BTreeMap::new();
    let mut remaining = MAX_BYTES;
    for p in &m.models {
        let bytes = super::bounded_file(dir, p, remaining, "models exceed 2 MiB per resource")
            .map_err(|e| format!("{p}: {e}"))?;
        remaining -= bytes.len();
        let text = String::from_utf8(bytes).map_err(|e| format!("{p}: {e}"))?;
        validate(&text).map_err(|e| format!("{p}: {e}"))?;
        files.insert(p.clone(), text);
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "4505b9a7a2643c1d017b13a71b1fdec6a2c374cb7f70a3795dc7a8e48cd8c9f2";

    fn data() -> String {
        format!(r#"{{"version":1,"parts":[{{"part":0,"lod":0,"low":[-1,-1,0],"high":[1,1,2],
            "points":[2400,"{SHA}"],"triangles":[672,"{SHA}"],
            "corners":[[0,0,0,0,0,1],[1,0,0,0,0,1],[0,1,2,0,0,1]],"faces":[[0,1,2]]}}]}}"#)
    }

    #[test]
    fn strict_schema() {
        assert_eq!(validate(&data()), Ok(1));
        for (from, to) in [
            ("\"version\":1", "\"version\":2"),
            ("\"lod\":0", "\"lod\":4"),
            ("[2400,", "[0,"),
            (SHA, "abc"),
            ("[0,1,2,0,0,1]", "[0,1,3000,0,0,1]"),
            ("[0,1,2,0,0,1]", "[0,1,2,0,0,2]"),
            ("[[0,1,2]]", "[[0,1,3]]"),
            ("\"high\":[1,1,2]", "\"high\":[1,1,-1]"),
            ("\"faces\"", "\"script\":1,\"faces\""),
        ] {
            assert!(validate(&data().replacen(from, to, 1)).is_err(), "{to}");
        }
        let mut twice: serde_json::Value = serde_json::from_str(&data()).unwrap();
        let part = twice["parts"][0].clone();
        twice["parts"].as_array_mut().unwrap().push(part);
        assert!(validate(&twice.to_string()).unwrap_err().contains("twice"));
    }

    #[test]
    fn declarations_checked_before_io() {
        let path = "models/kiosk.model.json";
        let mut m = Manifest { models: vec![path.into(), "models/Kiosk.model.json".into()], ..Default::default() };
        let dir = Path::new("missing");
        assert!(load(dir, &m).unwrap_err().contains("duplicate"));
        m.models.pop();
        m.files.push(path.into());
        assert!(load(dir, &m).unwrap_err().contains("models-only"));
        m.client_scripts.push("client.luau".into());
        assert!(load(dir, &m).unwrap_err().contains("duplicate"));
        m.files.clear();
        for p in ["../a.model.json", "models/a.json", "maps/a.model.json"] {
            m.models = vec![p.into()];
            assert!(load(dir, &m).unwrap_err().contains("expected models/"));
        }
        m.models = vec![path.into(); MAX_FILES + 1];
        assert!(load(dir, &m).unwrap_err().contains("at most"));
    }

    #[test]
    fn only_declared_files_are_content_in_the_bundle() {
        let dir = std::env::temp_dir().join(format!("sixm-models-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(dir.join("models")).unwrap();
        std::fs::write(dir.join("models/kiosk.model.json"), data()).unwrap();
        std::fs::write(dir.join("models/extra.model.json"), data()).unwrap();
        std::fs::write(dir.join("client.luau"), "").unwrap();
        let mut m = Manifest {
            models: vec!["models/kiosk.model.json".into()],
            client_scripts: vec!["client.luau".into()],
            files: vec!["models/extra.model.json".into()],
            ..Default::default()
        };
        let bundle = super::super::client_bundle("demo", &dir, &m, None, &Default::default()).unwrap();
        assert!(bundle.files.contains_key("models/extra.model.json"));
        let (maps, models) = sixm_script::content::declared(&bundle.files).unwrap();
        assert!(maps.is_empty());
        assert_eq!(models.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["models/kiosk.model.json"]);
        m.files = vec![sixm_script::content::INDEX.into()];
        assert!(super::super::client_bundle("demo", &dir, &m, None, &Default::default()).unwrap_err().contains("reserved"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
