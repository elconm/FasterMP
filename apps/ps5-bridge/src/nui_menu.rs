//! M15b50m: NUI fallback menus. A client resource whose HTML page (NUI) can't be drawn on the PS5 gets a
//! list menu on the left panel instead, worked with the pad. Three sources:
//! - SixM's own menu library (`SixMModMenu`, peds/menu.luau): its `sixm-mod-menu:show` message is drawn
//!   row by row (buttons, toggles, choices, sliders, submenus) and picks go back to `mod-menu-action`
//!   exactly as its page sends them;
//! - any other page: the lists of labelled items in its messages, picked through its one callback;
//! - a resource's own adapter (`ps5menu.show`, e.g. from a shipped ps5_menu.luau).
//! Pure logic here (no Lua): parse, draw, and what a pad press means.

use crate::host::{Panel, Row, Tone};
use serde_json::{Value as Json, json};

pub const SHOW: &str = "sixm-mod-menu:show";
pub const HIDE: &str = "sixm-mod-menu:hide";
pub const MOD_CB: &str = "mod-menu-action";
const LIST: usize = 14; // rows shown at once
const COLS: u16 = 44;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: Json,
    pub label: String,
    pub detail: String,
    pub kind: String, // button toggle choice submenu slider text section info (generic and adapter: button)
    pub value: Json,
    pub options: Vec<(String, String)>,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// SixMModMenu: the revision its callback checks.
    Mod { revision: Json, can_back: bool },
    /// Any page: the item (its own table) goes to this callback, if there is just one.
    Generic { callback: Option<String> },
    Adapter,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: String,
    pub page: String,
    pub note: String,
    pub items: Vec<Item>,
    pub at: usize,
    pub source: Source,
}

/// What a press asks for: a callback with data (page sources), the adapter's pick, or closing.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Callback(String, Json),
    Adapter(Json),
    Close,
}

fn text(v: &Json, n: usize) -> String {
    let s = match v { Json::String(s) => s.clone(), Json::Number(x) => x.to_string(), _ => String::new() };
    crate::host::ps5_words(&s).chars().filter(|c| !c.is_control()).take(n).collect()
}
fn num(v: &Json, d: f64) -> f64 { v.as_f64().filter(|x| x.is_finite()).unwrap_or(d) }

fn first_selectable(items: &[Item], from: usize) -> usize {
    (from..items.len()).chain(0..from).find(|&i| selectable(&items[i])).unwrap_or(0)
}
fn selectable(i: &Item) -> bool { !i.disabled && i.kind != "section" && i.kind != "info" }

/// SixMModMenu's show message. `prev`: the menu shown before, to keep the cursor on the same row.
pub fn from_mod(m: &Json, prev: Option<&Menu>) -> Menu {
    let items: Vec<Item> = m["rows"].as_array().map(|r| r.iter().take(24).map(|r| Item {
        id: r["id"].clone(),
        label: text(&r["label"], 60),
        detail: text(&r["detail"], 120),
        kind: r["kind"].as_str().unwrap_or("button").to_owned(),
        value: r["value"].clone(),
        options: r["options"].as_array().map(|o| o.iter().take(12).map(|o| (text(&o["id"], 48), text(&o["label"], 40))).collect()).unwrap_or_default(),
        min: num(&r["min"], 0.0),
        max: num(&r["max"], 0.0),
        step: num(&r["step"], 1.0).max(1e-6),
        disabled: r["disabled"] == Json::Bool(true),
    }).collect()).unwrap_or_default();
    let page = text(&m["page"], 60);
    let at = prev.filter(|p| p.page == page).and_then(|p| p.items.get(p.at)).and_then(|old| items.iter().position(|i| i.id == old.id));
    Menu {
        title: text(&m["title"], 60),
        note: text(&m["note"], 120),
        at: at.unwrap_or_else(|| first_selectable(&items, 0)),
        page,
        items,
        source: Source::Mod { revision: m["revision"].clone(), can_back: m["canBack"] == Json::Bool(true) },
    }
}

/// Any other page's message: its longest list of labelled tables (up to 2 levels down), or None.
pub fn from_generic(owner: &str, m: &Json, callback: Option<String>) -> Option<Menu> {
    fn label(v: &Json) -> Option<String> {
        ["label", "title", "name", "text"].iter().find_map(|k| v[*k].as_str().filter(|s| !s.is_empty()).map(|s| s.to_owned()))
    }
    fn lists<'a>(v: &'a Json, depth: u8, out: &mut Vec<&'a Vec<Json>>) {
        match v {
            Json::Array(a) if a.iter().filter(|x| label(x).is_some()).count() >= 1 => out.push(a),
            Json::Object(o) if depth < 2 => for x in o.values() { lists(x, depth + 1, out) },
            _ => {}
        }
    }
    let mut found = Vec::new();
    lists(m, 0, &mut found);
    let list = found.into_iter().max_by_key(|a| a.len())?;
    let items: Vec<Item> = list.iter().filter_map(|x| {
        let l = label(x)?;
        Some(Item { id: x.clone(), label: text(&Json::String(l), 60), detail: text(&x["description"], 120), kind: "button".into(),
            value: Json::Null, options: vec![], min: 0.0, max: 0.0, step: 1.0, disabled: x["disabled"] == Json::Bool(true) })
    }).take(40).collect();
    let title = ["title", "header", "heading"].iter().find_map(|k| m[*k].as_str()).map(|s| text(&Json::String(s.into()), 60)).unwrap_or_else(|| owner.to_owned());
    Some(Menu { title, page: String::new(), note: if callback.is_none() { "no single callback: items shown only".into() } else { String::new() },
        at: first_selectable(&items, 0), items, source: Source::Generic { callback } })
}

/// The adapter's rows: `{id, label, detail?, disabled?}`.
pub fn from_adapter(title: &str, rows: &Json) -> Menu {
    let items: Vec<Item> = rows.as_array().map(|r| r.iter().take(40).map(|r| Item {
        id: r["id"].clone(), label: text(&r["label"], 60), detail: text(&r["detail"], 120), kind: if r["kind"] == "section" { "section".into() } else { "button".into() },
        value: Json::Null, options: vec![], min: 0.0, max: 0.0, step: 1.0, disabled: r["disabled"] == Json::Bool(true),
    }).collect()).unwrap_or_default();
    Menu { title: text(&Json::String(title.into()), 60), page: String::new(), note: String::new(), at: first_selectable(&items, 0), items, source: Source::Adapter }
}

fn value_text(i: &Item) -> String {
    match i.kind.as_str() {
        "toggle" => if i.value == Json::Bool(true) { "[ON]".into() } else { "[off]".into() },
        "choice" => {
            let v = i.value.as_str().unwrap_or("");
            format!("< {} >", i.options.iter().find(|o| o.0 == v).map_or(v, |o| o.1.as_str()))
        }
        "slider" => format!("< {} >", num(&i.value, i.min)),
        "submenu" => ">".into(),
        "text" => "(type on the companion page)".into(),
        "info" => text(&i.value, 30),
        _ => String::new(),
    }
}

pub fn draw(m: &Menu) -> Panel {
    let span = |c: u16, t: String, n: u8| (c, t, Tone::Named(n));
    let mut rows = vec![Row { band: 1, spans: vec![span(0, m.title.clone(), 1)] }];
    if !m.page.is_empty() && m.page != m.title { rows.push(Row { band: 4, spans: vec![span(0, m.page.clone(), 1)] }); }
    let first = m.at.saturating_sub(LIST / 2).min(m.items.len().saturating_sub(LIST));
    if first > 0 { rows.push(Row { band: 0, spans: vec![span(0, "  ...".into(), 2)] }); }
    for (k, i) in m.items.iter().enumerate().skip(first).take(LIST) {
        let band = if k == m.at { 2 } else if i.kind == "section" { 3 } else { 0 };
        let tone = if i.disabled { 2 } else if i.kind == "section" { 1 } else { 0 };
        let mut spans = vec![span(1, i.label.clone(), tone)];
        let v = value_text(i);
        if !v.is_empty() { spans.push(span(28, v, if i.value == Json::Bool(true) { 4 } else { 3 })); }
        rows.push(Row { band, spans });
    }
    if first + LIST < m.items.len() { rows.push(Row { band: 0, spans: vec![span(0, "  ...".into(), 2)] }); }
    if let Some(d) = m.items.get(m.at).map(|i| &i.detail).filter(|d| !d.is_empty()) { rows.push(Row { band: 0, spans: vec![span(0, d.clone(), 2)] }); }
    if !m.note.is_empty() { rows.push(Row { band: 0, spans: vec![span(0, m.note.clone(), 5)] }); }
    rows.push(Row { band: 3, spans: vec![span(0, "X pick  O back  arrows move/change".into(), 2)] });
    Panel { columns: COLS, rows }
}

/// One tick's presses (pad bits): moves the cursor, and says what to send. Up/down move;
/// left/right change a toggle, choice or slider (sent at once, as the page does); X picks; O goes back.
pub fn press(m: &mut Menu, pressed: u32) -> Option<Pick> {
    use crate::host::pad::*;
    let n = m.items.len();
    if pressed & CIRCLE != 0 {
        return match &m.source {
            Source::Mod { revision, .. } => Some(Pick::Callback(MOD_CB.into(), json!({"action": "back", "revision": revision}))),
            _ => Some(Pick::Close),
        };
    }
    if n == 0 { return None; }
    for (bit, step) in [(UP, n - 1), (DOWN, 1)] {
        if pressed & bit != 0 {
            let mut k = m.at;
            for _ in 0..n { k = (k + step) % n; if selectable(&m.items[k]) { break; } }
            m.at = k;
            return None;
        }
    }
    let i = m.items.get(m.at)?.clone();
    if !selectable(&i) { return None; }
    let dir = if pressed & RIGHT != 0 { 1i32 } else if pressed & LEFT != 0 { -1 } else { 0 };
    let cross = pressed & CROSS != 0;
    let value = match i.kind.as_str() {
        "toggle" if cross || dir != 0 => Some(Json::Bool(i.value != Json::Bool(true))),
        "choice" if (cross || dir != 0) && !i.options.is_empty() => {
            let at = i.options.iter().position(|o| Some(o.0.as_str()) == i.value.as_str()).unwrap_or(0) as i32;
            let k = (at + if dir == 0 { 1 } else { dir }).rem_euclid(i.options.len() as i32) as usize;
            Some(Json::String(i.options[k].0.clone()))
        }
        "slider" if dir != 0 => {
            let v = (num(&i.value, i.min) + dir as f64 * i.step).clamp(i.min, i.max);
            let ticks = ((v - i.min) / i.step).round();
            Some(json!(i.min + ticks * i.step))
        }
        "text" | "slider" | "toggle" | "choice" => return None,
        _ if cross => Some(Json::Null),
        _ => return None,
    };
    let v = value?;
    match &m.source {
        Source::Mod { revision, .. } => {
            let mut d = json!({"action": "select", "id": i.id, "revision": revision});
            if !v.is_null() { d["value"] = v.clone(); m.items[m.at].value = v; }
            Some(Pick::Callback(MOD_CB.into(), d))
        }
        Source::Generic { callback: Some(cb) } => Some(Pick::Callback(cb.clone(), i.id.clone())),
        Source::Generic { callback: None } => None,
        Source::Adapter => Some(Pick::Adapter(i.id.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::pad::*;

    fn modmsg() -> Json {
        json!({"action": SHOW, "revision": 7, "title": "Player menu", "page": "Main", "canBack": false, "rows": [
            {"id": "s", "label": "Cars", "kind": "section"},
            {"id": "car", "label": "Spawn car", "kind": "button"},
            {"id": "god", "label": "God", "kind": "toggle", "value": false},
            {"id": "wx", "label": "Weather", "kind": "choice", "value": "sun", "options": [{"id": "sun", "label": "Sunny"}, {"id": "rain", "label": "Rain"}]},
            {"id": "vol", "label": "Volume", "kind": "slider", "value": 5, "min": 0, "max": 10, "step": 5},
            {"id": "more", "label": "More", "kind": "submenu"}]})
    }

    #[test]
    fn mod_menu_navigation() {
        let mut m = from_mod(&modmsg(), None);
        assert_eq!(m.at, 1, "starts on the first selectable row, not the section");
        assert_eq!(press(&mut m, CROSS), Some(Pick::Callback(MOD_CB.into(), json!({"action": "select", "id": "car", "revision": 7}))));
        press(&mut m, DOWN);
        assert_eq!(press(&mut m, CROSS), Some(Pick::Callback(MOD_CB.into(), json!({"action": "select", "id": "god", "revision": 7, "value": true}))));
        press(&mut m, DOWN);
        assert_eq!(press(&mut m, RIGHT), Some(Pick::Callback(MOD_CB.into(), json!({"action": "select", "id": "wx", "revision": 7, "value": "rain"}))));
        press(&mut m, DOWN);
        assert_eq!(press(&mut m, RIGHT), Some(Pick::Callback(MOD_CB.into(), json!({"action": "select", "id": "vol", "revision": 7, "value": 10.0}))));
        assert_eq!(press(&mut m, RIGHT), Some(Pick::Callback(MOD_CB.into(), json!({"action": "select", "id": "vol", "revision": 7, "value": 10.0}))), "clamped");
        assert_eq!(press(&mut m, CROSS), None, "X on a slider does nothing");
        press(&mut m, DOWN);
        press(&mut m, DOWN);
        assert_eq!(m.at, 1, "wraps past the section");
        assert_eq!(press(&mut m, CIRCLE), Some(Pick::Callback(MOD_CB.into(), json!({"action": "back", "revision": 7}))));
        let p = draw(&m);
        assert!(p.rows.len() >= 8 && p.rows.iter().any(|r| r.band == 2));
        // a new revision of the same page keeps the cursor on the same row
        m.at = 4;
        let again = from_mod(&modmsg(), Some(&m));
        assert_eq!(again.at, 4);
    }

    #[test]
    fn generic_and_adapter() {
        let msg = json!({"type": "open", "data": {"title": "Shop", "items": [{"name": "Bread", "price": 2}, {"name": "Milk"}]}});
        let mut m = from_generic("shop", &msg, Some("buy".into())).unwrap();
        assert_eq!(m.items.len(), 2);
        press(&mut m, DOWN);
        assert_eq!(press(&mut m, CROSS), Some(Pick::Callback("buy".into(), json!({"name": "Milk"}))));
        assert_eq!(press(&mut m, CIRCLE), Some(Pick::Close));
        assert!(from_generic("x", &json!({"type": "hud", "hp": 3}), None).is_none());
        let mut a = from_adapter("Garage", &json!([{"id": 1, "label": "Car A"}, {"id": "b", "label": "Car B", "disabled": true}, {"id": 3, "label": "Car C"}]));
        press(&mut a, DOWN);
        assert_eq!(press(&mut a, CROSS), Some(Pick::Adapter(json!(3))), "skips the disabled row");
    }
}
