use mlua::{LuaSerdeExt, Value};
use serde_json::{Value as Json, json};
use sixm_script::{Limits, Vm};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const PEDS: &str = include_str!("../../../apps/sixm-server/resources/peds/client.luau");
const MENU: &str = include_str!("../../../apps/sixm-server/resources/peds/menu.luau");
const CHAT: &str = include_str!("../../../apps/sixm-server/resources/chat/client.luau");

struct Harness {
    vm: Vm,
    key: Rc<RefCell<String>>,
    messages: Rc<RefCell<Vec<Json>>>,
    focus: Rc<Cell<bool>>,
    native: Rc<Cell<usize>>,
    calls: Rc<RefCell<Vec<String>>>,
}
impl Harness {
    fn new(ready: bool) -> Self {
        let vm = Vm::new("server-menu-test", Limits::CLIENT, |_| {}).unwrap();
        let key = Rc::new(RefCell::new(String::new()));
        let messages = Rc::new(RefCell::new(Vec::new()));
        let focus = Rc::new(Cell::new(false));
        let native = Rc::new(Cell::new(0));
        let calls = Rc::new(RefCell::new(Vec::new()));
        vm.enable_nui_callbacks().unwrap();
        let m = messages.clone();
        vm.function("", "SendNUIMessage", move |lua, v: Value| {
            m.borrow_mut().push(lua.from_value(v)?);
            Ok(true)
        })
        .unwrap();
        let f = focus.clone();
        vm.function("", "SetNuiFocus", move |_, (key, _): (bool, bool)| {
            f.set(key);
            Ok(true)
        })
        .unwrap();
        let f = focus.clone();
        vm.function("", "IsNuiFocused", move |_, (): ()| Ok(f.get()))
            .unwrap();
        vm.function("", "IsNuiReady", move |_, (): ()| Ok(ready))
            .unwrap();
        vm.function("", "SetNuiFocusKeepInput", |_, _: bool| Ok(true))
            .unwrap();
        let k = key.clone();
        vm.function("input", "pressed", move |_, v: String| Ok(*k.borrow() == v))
            .unwrap();
        vm.function("input", "capture", |_, _: bool| Ok(()))
            .unwrap();
        vm.function("input", "text", |_, _: bool| Ok(())).unwrap();
        vm.function("input", "typed", |_, (): ()| Ok(String::new()))
            .unwrap();
        let n = native.clone();
        vm.function("ui", "show", move |_, _: mlua::MultiValue| {
            n.set(n.get() + 1);
            Ok(true)
        })
        .unwrap();
        vm.function("ui", "hide", |_, _: String| Ok(())).unwrap();
        vm.function("ui", "notify", |_, _: mlua::MultiValue| Ok(()))
            .unwrap();
        vm.function("files", "read", |_, name: String| {
            Ok(match name.as_str() {
                "vehicles.txt" => "Street|Example Sedan|000000ff",
                "peds.txt" => "Sample|Example Ped|000000ab",
                _ => "",
            })
        })
        .unwrap();
        let c = calls.clone();
        vm.function("", "execute", move |_, x: String| {
            c.borrow_mut().push(x);
            Ok(())
        })
        .unwrap();
        let c = calls.clone();
        vm.function("net", "emit", move |_, (event, msg): (String, String)| {
            c.borrow_mut().push(format!("{event}:{msg}"));
            Ok(())
        })
        .unwrap();
        vm.function("skin", "set", |_, _: String| Ok(())).unwrap();
        vm.function("skin", "reset", |_, (): ()| Ok(())).unwrap();
        Self {
            vm,
            key,
            messages,
            focus,
            native,
            calls,
        }
    }
    fn tick(&self, key: &str) {
        *self.key.borrow_mut() = key.to_owned();
        let errors = self.vm.fire("tick", &[]);
        assert!(errors.is_empty(), "{errors:?}");
    }
    fn last(&self) -> Json {
        self.messages.borrow().last().unwrap().clone()
    }
    fn nui(&self, route: &str, data: Json) -> Json {
        let r = Rc::new(RefCell::new(None));
        let t = r.clone();
        self.vm
            .dispatch_nui(route, &data, move |x| *t.borrow_mut() = Some(x.unwrap()))
            .unwrap();
        let result = r.borrow_mut().take().unwrap();
        result
    }
}
#[test]
fn spawn_reuses_framework_and_preserves_classic_and_car_routes() {
    let h = Harness::new(true);
    h.vm.load("menu.luau", MENU).unwrap();
    h.vm.load("client.luau", PEDS).unwrap();
    h.tick("f3");
    assert!(h.focus.get());
    assert_eq!(h.last()["page"], "FasterMP menu");
    assert_eq!(h.last()["canBack"], false);
    let click = |h: &Harness, id: &str| {
        h.nui(
            "mod-menu-action",
            json!({"action":"select","id":id,"revision":h.last()["revision"]}),
        )
    };
    assert_eq!(click(&h, "entry-1")["ok"], true);
    assert_eq!(h.last()["page"], "Vehicles");
    assert_eq!(h.last()["canBack"], true);
    // The way to remove a car comes before the categories; a category says
    // how many it holds.
    assert_eq!(h.last()["rows"][0]["label"], "Remove my vehicle");
    assert_eq!(h.last()["rows"][1]["actionLabel"], "1");
    assert_eq!(h.last()["rows"][1]["opens"], true);
    assert_eq!(click(&h, "entry-2")["ok"], true);
    assert_eq!(h.last()["page"], "Street");
    let r = h.nui(
        "mod-menu-action",
        json!({"action":"back","revision":h.last()["revision"]}),
    );
    assert_eq!(r["ok"], true);
    assert_eq!(h.last()["page"], "Vehicles");
    click(&h, "entry-2");
    click(&h, "entry-1");
    assert_eq!(*h.calls.borrow(), ["peds:open:1", "car 000000ff"]);
    assert!(!h.focus.get());
    let h = Harness::new(false);
    h.vm.load("menu.luau", MENU).unwrap();
    h.vm.load("client.luau", PEDS).unwrap();
    h.tick("f3");
    assert!(!h.focus.get());
    assert!(h.native.get() > 0);
}
fn menu_harness(ready: bool, pages: Json) -> Harness {
    let h = Harness::new(ready);
    h.vm.load("menu.luau", MENU).unwrap();
    h.vm.load("client.luau", PEDS).unwrap();
    h.tick("f3");
    assert_eq!(*h.calls.borrow(), ["peds:open:1"]);
    assert!(h.vm.fire_net("peds:pages", None, &[json!("1"), pages]).is_empty());
    h
}
fn reply(h: &Harness, pages: Json) {
    assert!(h.vm.fire_net("peds:pages", None, &[json!("1"), pages]).is_empty());
}
fn labels(h: &Harness) -> Vec<String> {
    h.last()["rows"].as_array().unwrap().iter().map(|r| r["label"].as_str().unwrap().to_owned()).collect()
}
fn click(h: &Harness, id: &str) -> Json {
    h.nui("mod-menu-action", json!({"action":"select","id":id,"revision":h.last()["revision"]}))
}
#[test]
fn menu_limits_rows_and_releases_focus_before_settings() {
    let h = menu_harness(true, json!({"settings":true,"controls":false,"other":true}));
    // Everything is in the one main list; what is not allowed is left out.
    assert_eq!(labels(&h), ["Vehicles", "Characters", "FasterMP settings"]);
    assert_eq!(click(&h, "entry-3")["ok"], true);
    assert_eq!(*h.calls.borrow(), ["peds:open:1", "settings"]);
    assert!(!h.focus.get());
    let h = menu_harness(false, json!({"controls":true}));
    assert!(!h.focus.get());
    assert!(h.native.get() > 0);
    h.tick("enter");
    h.tick("backspace");
    h.tick("escape");
    assert_eq!(*h.calls.borrow(), ["peds:open:1"]);
}
#[test]
fn player_menu_policy_is_scoped_and_rate_limited() {
    let vm = Vm::new("menu-policy", Limits::SERVER, |_| {}).unwrap();
    vm.load("fixtures", r#"
        function player(id) if id == 7 then return {id=id} end end
        function is_admin(id) return false end
        replies = 0
        net.emit = function(target, name, ticket, pages)
            assert(target == 7 and name == "peds:pages" and ticket == "1")
            assert(pages.settings and pages.controls and not pages.unknown)
            replies += 1
        end
    "#).unwrap();
    vm.load("policy", include_str!("../../../apps/sixm-server/resources/peds/server.luau")).unwrap();
    for (id, ticket) in [(0, "1"), (8, "1"), (7, ""), (7, "1"), (7, "2")] {
        assert!(vm.fire_net("peds:open", Some(id), &[json!(ticket)]).is_empty());
    }
    vm.load("check", "assert(replies == 1)").unwrap();
}
#[test]
fn menu_ignores_expired_receipt_before_timer_dispatch() {
    let h = Harness::new(true);
    let clock = Rc::new(Cell::new(0.0_f64));
    let time = clock.clone();
    h.vm.function("", "now", move |_, ()| Ok(time.get())).unwrap();
    h.vm.load("menu.luau", MENU).unwrap();
    h.vm.load("client.luau", PEDS).unwrap();
    h.tick("f3");
    let before = h.last();
    clock.set(3.5);
    assert!(h.vm.fire_net("peds:pages", None, &[json!("1"), json!({"settings":true})]).is_empty());
    assert_eq!(h.last(), before);
}
#[test]
fn empty_policy_preserves_stock_and_late_receipts_do_not_reopen() {
    let h = menu_harness(true, json!({}));
    assert_eq!(h.last()["page"], "FasterMP menu");
    assert_eq!(labels(&h), ["Vehicles", "Characters"]);
    h.nui("mod-menu-action", json!({"action":"close","revision":h.last()["revision"]}));
    assert!(!h.focus.get());
    assert!(h.vm.fire_net("peds:pages", None, &[json!("1"), json!({"settings":true})]).is_empty());
    h.tick("");
    assert!(!h.focus.get());
}
#[test]
fn finding_a_car_does_not_spawn_or_delete() {
    let h = menu_harness(true, json!({"cars":true}));
    for id in ["entry-1","entry-1","entry-1"] {
        assert_eq!(click(&h,id)["ok"],true);
    }
    assert_eq!(h.last()["page"],"Example Sedan");
    assert_eq!(*h.calls.borrow(), ["peds:open:1"]);
    // Only its own row asks for the car.
    assert_eq!(labels(&h), ["Bring it here", "Pin for this session"]);
    assert_eq!(click(&h,"entry-1")["ok"],true);
    assert_eq!(*h.calls.borrow(), ["peds:open:1", "car 000000ff"]);
}
#[test]
fn roster_is_a_local_snapshot_and_ping_is_ours() {
    let h = Harness::new(true);
    h.vm.function("", "players", |lua, ()| lua.to_value(&json!([{"id":7,"name":"Test"}]))).unwrap();
    h.vm.function("", "roster_session", |lua, ()| lua.to_value(&json!({"latency":23}))).unwrap();
    h.vm.load("menu.luau", MENU).unwrap();
    h.vm.load("client.luau", PEDS).unwrap();
    h.tick("f3");
    assert!(h.vm.fire_net("peds:pages", None, &[json!("1"),json!({"players":true})]).is_empty());
    for id in ["entry-3", "entry-1"] {
        assert_eq!(click(&h, id)["ok"], true);
    }
    assert_eq!(h.last()["page"], "Players | my ping: 23 ms");
    assert_eq!(h.last()["rows"][1]["kind"], "info");
    assert_eq!(h.last()["rows"][1]["label"], "#7 Test");
    assert_eq!(*h.calls.borrow(), ["peds:open:1"]);
}
#[test]
fn pinning_a_character_does_not_apply_it() {
    let h = menu_harness(true, json!({"looks":true}));
    h.vm.load("guard", "skin.set = function() error('unexpected change') end").unwrap();
    // Characters, Find by name, the one there is, Pin: back in Characters.
    for id in ["entry-2", "entry-1", "entry-1", "entry-2"] {
        assert_eq!(click(&h, id)["ok"], true);
    }
    assert_eq!(h.last()["page"], "Characters");
    assert_eq!(labels(&h), ["Find by name", "Be yourself again", "Pinned", "Sample"]);
    assert_eq!(click(&h, "entry-3")["ok"], true);
    assert_eq!(h.last()["page"], "Pinned");
    assert_eq!(h.last()["rows"][0]["label"], "Example Ped");
    assert_eq!(*h.calls.borrow(), ["peds:open:1"]);
}
#[test]
fn chat_keeps_user_commands_server_messages_and_fallback() {
    let h = Harness::new(true);
    h.vm.load("client.luau", CHAT).unwrap();
    h.tick("t");
    assert_eq!(h.last()["open"], true);
    assert!(h.focus.get());
    assert_eq!(
        h.nui(
            "server-chat",
            json!({"action":"send","text":"line\\nline\n"})
        )["ok"],
        false
    );
    assert_eq!(
        h.nui("server-chat", json!({"action":"send","text":" hello "}))["ok"],
        true
    );
    assert_eq!(*h.calls.borrow(), ["chat:message:hello"]);
    assert!(!h.focus.get());
    h.tick("slash");
    assert_eq!(h.last()["initial"], "/");
    h.nui("server-chat", json!({"action":"send","text":"/players"}));
    assert_eq!(*h.calls.borrow(), ["chat:message:hello", "players"]);
    let failed = Harness::new(false);
    failed.vm.load("client.luau", CHAT).unwrap();
    failed.tick("t");
    assert!(failed.native.get() > 0);
    assert!(!failed.focus.get());
}

#[test]
fn chat_shows_player_ids_by_names_only_when_the_setting_is_on() {
    let lines = |h: &Harness| -> Vec<String> {
        // The page is sent at most every 0.2 s.
        std::thread::sleep(std::time::Duration::from_millis(250));
        h.tick("");
        let last = h.last();
        let rows = last["lines"].as_array().unwrap();
        rows.iter()
            .map(|row| {
                row.as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p["text"].as_str().unwrap())
                    .collect()
            })
            .collect()
    };
    let chat = |ids: Option<Rc<Cell<bool>>>| {
        let h = Harness::new(true);
        if let Some(ids) = ids {
            h.vm.function("chat", "show_ids", move |_, (): ()| Ok(ids.get()))
                .unwrap();
        }
        h.vm.function("", "me", |lua, (): ()| {
            lua.to_value(&json!({"id": 5, "name": "Ann"}))
        })
        .unwrap();
        h.vm.load("client.luau", CHAT).unwrap();
        for m in [
            json!({"kind": "say", "author": "Ann", "author_id": 5, "color": [1, 2, 3], "text": "hello"}),
            json!({"kind": "near", "author": "Bo", "author_id": 7, "text": "hi"}),
            json!({"kind": "me", "author": "Bo", "author_id": 7, "text": "waves"}),
            json!({"kind": "whisper", "author": "Ann", "author_id": 5, "to": 7, "to_name": "Bo", "text": "psst"}),
            json!({"kind": "whisper", "author": "Bo", "author_id": 7, "to": 5, "to_name": "Ann", "text": "yes?"}),
            json!({"kind": "server", "author": "server", "author_id": 0, "text": "restart soon"}),
            // Another resource's line, with no player.
            json!({"kind": "say", "author": "Bot", "text": "beep"}),
        ] {
            assert!(h.vm.fire("chat:add", &[m]).is_empty());
        }
        // Open, the box shows more lines than closed.
        h.tick("t");
        h
    };
    let plain = [
        "Ann: hello",
        "(near) Bo: hi",
        "* Bo waves",
        "(to Bo) psst",
        "(from Bo) yes?",
        "server: restart soon",
        "Bot: beep",
    ];
    // A game without the setting shows names only.
    assert_eq!(lines(&chat(None)), plain);
    let ids = Rc::new(Cell::new(false));
    let h = chat(Some(ids.clone()));
    assert_eq!(lines(&h), plain, "off at first");
    // Turned on, the lines already there show the IDs too.
    ids.set(true);
    assert_eq!(
        lines(&h),
        [
            "Ann #5: hello",
            "(near) Bo #7: hi",
            "* Bo #7 waves",
            "(to Bo #7) psst",
            "(from Bo #7) yes?",
            "server: restart soon",
            "Bot: beep",
        ]
    );
    ids.set(false);
    assert_eq!(lines(&h), plain);
}

#[test]
fn chat_shows_an_admins_tag_before_the_name() {
    let h = Harness::new(true);
    let ids = Rc::new(Cell::new(false));
    let on = ids.clone();
    h.vm.function("chat", "show_ids", move |_, (): ()| Ok(on.get()))
        .unwrap();
    h.vm.function("", "me", |lua, (): ()| {
        lua.to_value(&json!({"id": 9, "name": "Cy"}))
    })
    .unwrap();
    h.vm.load("client.luau", CHAT).unwrap();
    let tag = json!({"text": "[Admin]", "color": [230, 60, 60], "bold": true});
    for m in [
        json!({"kind": "say", "author": "Ann", "author_id": 5, "text": "hello", "tag": tag}),
        json!({"kind": "near", "author": "Ann", "author_id": 5, "text": "hi", "tag": tag}),
        json!({"kind": "me", "author": "Ann", "author_id": 5, "text": "waves", "tag": tag}),
        json!({"kind": "whisper", "author": "Ann", "author_id": 5, "to": 9, "to_name": "Cy", "text": "psst", "tag": tag}),
        // Cy's own whisper: the tag is the one sending's, not shown on "(to".
        json!({"kind": "whisper", "author": "Cy", "author_id": 9, "to": 5, "to_name": "Ann", "text": "yes?", "tag": tag}),
        json!({"kind": "say", "author": "Bo", "author_id": 7, "text": "no tag"}),
        // A tag that isn't right is left out.
        json!({"kind": "say", "author": "Di", "author_id": 8, "text": "odd", "tag": {"text": "x".repeat(30), "color": [1, 2, 3]}}),
        json!({"kind": "say", "author": "Ed", "author_id": 6, "text": "odd", "tag": {"text": "[Admin]", "color": "red"}}),
    ] {
        assert!(h.vm.fire("chat:add", &[m]).is_empty());
    }
    h.tick("t");
    let page = |h: &Harness| {
        std::thread::sleep(std::time::Duration::from_millis(250));
        h.tick("");
        h.last()["lines"].as_array().unwrap().clone()
    };
    let texts = |lines: &[Json]| -> Vec<String> {
        lines
            .iter()
            .map(|row| {
                row.as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p["text"].as_str().unwrap())
                    .collect()
            })
            .collect()
    };
    let lines = page(&h);
    assert_eq!(
        texts(&lines),
        [
            "[Admin] Ann: hello",
            "(near) [Admin] Ann: hi",
            "* [Admin] Ann waves",
            "(from [Admin] Ann) psst",
            "(to Ann) yes?",
            "Bo: no tag",
            "Di: odd",
            "Ed: odd",
        ]
    );
    // The tag is a piece of its own, bold in its colour; the name is not bold.
    assert_eq!(
        lines[0][0],
        json!({"text": "[Admin] ", "color": [230, 60, 60], "bold": true})
    );
    assert!(lines[0][1].get("bold").is_none_or(|b| b == false));
    // With IDs on, the ID goes after the name.
    ids.set(true);
    assert_eq!(texts(&page(&h))[0], "[Admin] Ann #5: hello");
}

#[test]
fn the_chat_hands_admins_tags_to_a_game_that_draws_them_on_nameplates() {
    let h = Harness::new(true);
    let given = Rc::new(RefCell::new(Vec::<Json>::new()));
    let keep = given.clone();
    h.vm.function("chat", "set_tags", move |lua, list: Value| {
        keep.borrow_mut().push(lua.from_value(list)?);
        Ok(())
    })
    .unwrap();
    h.vm.load("client.luau", CHAT).unwrap();
    let list =
        json!([{"id": 5, "name": "Ann", "text": "[Admin]", "color": [230, 60, 60], "bold": false}]);
    assert!(h.vm.fire_net("chat:tags", None, &[list.clone()]).is_empty());
    let given = given.borrow();
    assert_eq!(given.len(), 2, "{given:?}");
    // None at first: not another server's.
    assert!(
        given[0].as_array().is_some_and(|a| a.is_empty())
            || given[0].as_object().is_some_and(|o| o.is_empty())
    );
    assert_eq!(given[1], list);
    // An older game, without the function, is left alone.
    let old = Harness::new(true);
    old.vm.load("client.luau", CHAT).unwrap();
    assert!(old.vm.fire_net("chat:tags", None, &[list]).is_empty());
}

#[test]
fn car_registration_does_not_claim_client_creation_or_remove_the_previous_car_on_failure() {
    let vm = Vm::new("car-test", Limits::SERVER, |_| {}).unwrap();
    let now = Rc::new(Cell::new(5.0_f64));
    let time = now.clone();
    vm.function("", "now", move |_, (): ()| Ok(time.get()))
        .unwrap();
    let next = Rc::new(Cell::new(Some(10u32)));
    let spawn = next.clone();
    vm.function("", "spawn_car", move |_, (id, model, options): (u32, String, mlua::Table)| {
        assert!(options.raw_get::<bool>("handoff")?);
        assert_eq!(id, 2);
        assert_eq!(model, "3d45e1e69ec09232");
        Ok(spawn.get())
    })
    .unwrap();
    let deleted = Rc::new(RefCell::new(Vec::new()));
    let removed = deleted.clone();
    vm.function("", "remove_held_car", move |_, id: u32| {
        removed.borrow_mut().push(id);
        Ok(true)
    })
    .unwrap();
    let notices = Rc::new(RefCell::new(Vec::<String>::new()));
    let out = notices.clone();
    vm.function(
        "net",
        "emit",
        move |_, (to, route, packet): (u32, String, mlua::Table)| {
            assert_eq!(to, 2);
            assert_eq!(route, "chat:add");
            out.borrow_mut().push(packet.get("text")?);
            Ok(())
        },
    )
    .unwrap();
    vm.load(
        "car",
        include_str!("../../../apps/sixm-server/resources/car/server.luau"),
    )
    .unwrap();
    let car = || vm.command("car", 2, &[], "car").unwrap().unwrap();
    car();
    assert!(
        notices
            .borrow()
            .last()
            .unwrap()
            .contains("Car #10 registered")
    );
    now.set(10.0);
    next.set(None);
    car();
    assert!(
        notices
            .borrow()
            .last()
            .unwrap()
            .contains("could not register")
    );
    assert!(deleted.borrow().is_empty());
    now.set(15.0);
    next.set(Some(11));
    car();
    // The script no longer deletes on replacement: the hub checks occupancy.
    assert!(deleted.borrow().is_empty());
    assert!(
        notices
            .borrow()
            .last()
            .unwrap()
            .contains("Car #11 registered")
    );
    vm.command("dv", 2, &[], "dv").unwrap().unwrap();
    assert_eq!(*deleted.borrow(), [2]);
}

#[test]
fn directory_sorts_filters_and_withdraws_a_focused_page() {
    let h = Harness::new(true);
    h.vm.load("directory", r#"
        epoch = 1
        ui.page = function(op, rev, id)
            if op == "epoch" then return epoch end
            if op == "list" then
                if epoch == 2 then return {} end
                return {
                    {title="Z",owner="z",rev=1,rows={{id="x",label="End",admin=true}}},
                    {title="B",owner="b",rev=2,rows={{id="list",label="List"}}},
                    {title="A",owner="a",rev=3,rows={{id="join",label="Ride",state=false},{id="end",label="End",admin=true}}},
                }
            end
            assert(op == "a" and rev == 3 and id == "join")
            picked = true
            return true
        end
    "#).unwrap();
    h.vm.load("menu.luau", MENU).unwrap();
    h.vm.load("client.luau", PEDS).unwrap();
    h.tick("f3");
    let rows = h.last()["rows"].clone();
    assert_eq!(rows.as_array().unwrap().len(),4);
    assert_eq!(rows[2]["label"],"A");
    assert_eq!(rows[3]["label"],"B");
    assert_eq!(click(&h,"entry-3")["ok"],true);
    assert_eq!(h.last()["rows"][0]["label"],"Ride");
    assert_eq!(h.last()["rows"][0]["actionLabel"],"Off");
    assert_eq!(labels(&h).len(),1);
    h.vm.load("stop","epoch = 2").unwrap();
    h.tick("");
    assert_eq!(h.last()["page"],"FasterMP menu");
    assert_eq!(click(&h,"entry-3")["ok"],false);
    h.vm.load("restart","epoch = 3").unwrap();
    h.tick("");
    click(&h,"entry-3");
    click(&h,"entry-1");
    h.vm.load("check","assert(picked)").unwrap();
    assert!(!h.focus.get());
}

/// An admin page arrives with the server's answer and sorts above the row that
/// is chosen: Enter, and the way back, still mean that row.
#[test]
fn rows_that_arrive_never_take_the_place_of_the_chosen_one() {
    for web in [true, false] {
        let h = Harness::new(web);
        h.vm.load("fixture", r#"
            epoch_now, titles = 1, {}
            players = function() return {} end
            list = {{title="Trips",owner="trips",rev=1,rows={{id="x",label="Go"}}},
                {title="Admin",owner="admin",rev=2,rows={{id="y",label="Kick",admin=true}}}}
            ui.page = function(op) if op == "epoch" then return epoch_now end; assert(op == "list"); return table.clone(list) end
            local show = ui.show
            ui.show = function(side, columns, rows) title = rows[1].spans[1][2]; return show(side, columns, rows) end
        "#).unwrap();
        h.vm.load("menu", MENU).unwrap();
        h.vm.load("client", PEDS).unwrap();
        h.tick("f3");
        if web {
            let trips = h.last()["rows"][2].clone();
            assert_eq!(trips["label"], "Trips");
            reply(&h, json!({"admin":true,"players":true}));
            assert_eq!(labels(&h), ["Vehicles", "Characters", "Admin", "Trips", "Players nearby"]);
            assert_eq!(h.last()["rows"][3]["id"], trips["id"], "the same row, the same id");
            let players = h.last()["rows"][4]["id"].as_str().unwrap().to_owned();
            assert_eq!(click(&h, &players)["ok"], true);
            // Another page comes while the list of players is open.
            h.vm.load("more", r#"table.insert(list,{title="Boats",owner="boats",rev=3,rows={{id="z",label="Row"}}}); epoch_now = 2"#).unwrap();
            h.tick("");
            h.nui("mod-menu-action", json!({"action":"back","revision":h.last()["revision"]}));
            assert_eq!(labels(&h), ["Vehicles", "Characters", "Admin", "Boats", "Trips", "Players nearby"]);
            assert_eq!(h.last()["cursor"], players, "back on the row it came from");
            // The page that is open is withdrawn: back, with nothing chosen.
            click(&h, trips["id"].as_str().unwrap());
            assert_eq!(h.last()["page"], "Trips");
            h.vm.load("gone", "table.remove(list, 1); epoch_now = 3").unwrap();
            h.tick("");
            assert_eq!(h.last()["page"], "FasterMP menu");
            assert_eq!(h.last()["cursor"], "none");
        } else {
            h.tick("down");
            h.tick("down");
            reply(&h, json!({"admin":true}));
            h.tick("enter");
            h.vm.load("chosen", r#"assert(title == "Trips", title)"#).unwrap();
            // Its page is withdrawn, at once or a moment before Enter is
            // pressed: nothing else opens until a row is chosen again.
            h.vm.load("gone", "trips = table.remove(list, 1); epoch_now = 2").unwrap();
            h.tick("enter");
            h.tick("");
            h.tick("enter");
            h.vm.load("main", r#"assert(title == "FasterMP menu", title)"#).unwrap();
            h.tick("down");
            h.tick("enter");
            h.vm.load("first", r#"assert(title == "Vehicles", title)"#).unwrap();
            // The same for a row of the main list itself.
            h.tick("backspace");
            h.vm.load("again", "table.insert(list, 1, trips); epoch_now = 3").unwrap();
            h.tick("down");
            h.tick("down");
            h.tick("down");
            h.vm.load("gone again", "table.remove(list, 1); epoch_now = 4").unwrap();
            h.tick("");
            h.tick("enter");
            h.vm.load("still main", r#"assert(title == "FasterMP menu", title)"#).unwrap();
        }
    }
}

#[test]
fn directory_churn_never_traps_input() {
    for web in [true,false] {
        let h = Harness::new(web);
        h.vm.load("fixture", r#"
            counter = 0
            ui.page = function(op)
                if op == "epoch" then counter += 1; return counter end
                assert(op == "list")
                return {{title="A",owner="a",rev=1,rows={{id="x",label="Count",number=counter}}}}
            end
            input.capture = function(active) captured = active end
        "#).unwrap();
        h.vm.load("menu", MENU).unwrap();
        h.vm.load("client", PEDS).unwrap();
        h.tick("f3");
        if web {
            click(&h, "entry-3");
            h.tick("");
            assert_eq!(h.last()["page"],"A");
            h.focus.set(false);
            h.tick("");
        } else {
            h.tick("down");
            h.tick("escape");
            h.vm.load("escape", "assert(not captured)").unwrap();
            h.tick("f3");
            h.vm.load("open", "assert(captured)").unwrap();
            h.tick("f3");
        }
        h.vm.load("close", "assert(not captured)").unwrap();
    }
}

#[test]
fn tab_completes_commands_players_and_help() {
    let h = Harness::new(true);
    h.vm.load(
        "fixture",
        r#"
        function me() return {id=1, name="Me"} end
        function players() return {{id=1,name="Me"},{id=2,name="Andy"},{id=3,name="Andrea"},{id=4,name="Tide"}} end
        function commands() return {{name="meet", help="meet friends", usage="/meet [#id | go | off]", details={"go: accept"}},
            {name="tp", help="go somewhere", usage="/tp [name]", details={"name: a player"}}} end
    "#,
    )
    .unwrap();
    h.vm.load("client.luau", CHAT).unwrap();
    // The server's, an admin's: /move is listed for admins only.
    let listed = json!([{"name":"time","help":"the time","usage":"/time [hh:mm]","details":["hh:mm: set it"],"complete":[["freeze","run"]]},
        {"name":"weather","help":"the weather","complete":[["rain","sunny","Thunder"],["now"]]},
        {"name":"w","help":"whisper"},{"name":"move","help":"as /tp"},
        {"name":"badge","help":"your tag","complete":[["on","off","text","colour","bold"]],
            "after":{"colour":["blue","red"],"bold":["on","off"]},"player_first":true}]);
    assert!(
        h.vm.fire_net("chat:suggestions", None, &[listed])
            .is_empty()
    );
    h.tick("t");
    let tab = |text: &str, step: u32| {
        let r = h.nui(
            "server-chat",
            json!({"action":"complete","text":text,"step":step}),
        );
        assert_eq!(r["ok"], true);
        (r["text"].as_str().unwrap().to_owned(), r["matches"].clone())
    };
    assert_eq!(tab("/t", 0).0, "/time ");
    assert_eq!(tab("/t", 1).0, "/tp ");
    assert_eq!(tab("/t", 2).0, "/time ", "around again");
    assert_eq!(tab("/me", 0).0, "/meet ", "this game's own commands too");
    assert_eq!(
        tab("/tp an", 0),
        ("/tp #3 ".into(), json!(["Andrea (#3)", "Andy (#2)"]))
    );
    assert_eq!(tab("/tp an", 1).0, "/tp #2 ");
    assert_eq!(tab("/tp m", 0).0, "/tp m", "never yourself");
    assert_eq!(
        tab("/tp #2 ti", 0).0,
        "/tp #2 #4 ",
        "/tp's second player"
    );
    assert_eq!(tab("/w an", 0).0, "/w #3 ");
    assert_eq!(
        tab("/w andy hi", 0).0,
        "/w andy hi",
        "a message isn't a name"
    );
    assert_eq!(tab("/tp @", 0).1, json!(["@a", "@p", "@r"]));
    // /kill: other players by name, and its four selectors after @.
    assert_eq!(tab("/kill an", 0).0, "/kill #3 ");
    assert_eq!(tab("/kill @", 0).1, json!(["@a", "@p", "@r", "@s"]));
    assert_eq!(tab("/kill @s", 0).0, "/kill @s ");
    assert_eq!(tab("/kill andy x", 0).0, "/kill andy x", "one value only");
    assert_eq!(tab("/help ti", 0).0, "/help time");
    assert_eq!(tab("/help /me", 0).0, "/help meet");
    assert_eq!(tab("hello", 0).0, "hello");
    assert_eq!(tab("/zzz", 0).0, "/zzz");
    // A command's own words, for each of its values in turn.
    assert_eq!(tab("/weather r", 0).0, "/weather rain ");
    assert_eq!(
        tab("/weather ", 0),
        ("/weather rain ".into(), json!(["rain", "sunny", "Thunder"]))
    );
    assert_eq!(
        tab("/weather ", 2).0,
        "/weather Thunder ",
        "as the command spells it"
    );
    assert_eq!(tab("/weather th", 0).0, "/weather Thunder ", "any case");
    assert_eq!(tab("/weather rain n", 0).0, "/weather rain now ");
    assert_eq!(
        tab("/weather rain now ", 0).0,
        "/weather rain now ",
        "no words for a third"
    );
    assert_eq!(tab("/weather x", 0).0, "/weather x");
    assert_eq!(tab("/time f", 0).0, "/time freeze ");
    // The second value's words go by the first: /badge colour, /badge bold.
    assert_eq!(
        tab("/badge ", 0).1,
        json!(["bold", "colour", "off", "on", "text"])
    );
    assert_eq!(
        tab("/badge colour ", 0),
        ("/badge colour blue ".into(), json!(["blue", "red"]))
    );
    assert_eq!(tab("/badge Bold o", 1).0, "/badge Bold on ");
    assert_eq!(
        tab("/badge text ", 0).0,
        "/badge text ",
        "a word of your own"
    );
    assert_eq!(tab("/badge on ", 0).0, "/badge on ");
    assert_eq!(
        tab("/badge bold on ", 0).0,
        "/badge bold on ",
        "nothing third"
    );
    // Or another player's #id first, by number or name, then the same words.
    assert_eq!(
        tab("/badge #", 0),
        (
            "/badge #3 ".into(),
            json!(["Andrea (#3)", "Andy (#2)", "Tide (#4)"])
        )
    );
    assert_eq!(tab("/badge #an", 1).0, "/badge #2 ");
    assert_eq!(tab("/badge #4", 0).0, "/badge #4 ");
    assert_eq!(tab("/badge #1", 0).0, "/badge #1", "never yourself");
    assert_eq!(tab("/badge #2 col", 0).0, "/badge #2 colour ");
    assert_eq!(tab("/badge #2 colour ", 0).1, json!(["blue", "red"]));
    assert_eq!(tab("/badge #2 text ", 0).0, "/badge #2 text ");
    assert_eq!(
        h.nui("server-chat", json!({"action":"complete","text":"/t"}))["ok"],
        false,
        "no step"
    );

    // /help <command>: how to type it and what each value means.
    let shown = |h: &Harness| -> Vec<String> {
        // The page is sent at most five times a second.
        std::thread::sleep(std::time::Duration::from_millis(250));
        h.tick("");
        let last = h.last();
        last["lines"]
            .as_array()
            .unwrap_or_else(|| panic!("{last}"))
            .iter()
            .map(|l| {
                l.as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|p| p["text"].as_str())
                    .collect::<String>()
            })
            .collect()
    };
    h.vm.command("help", 0, &["/tp".into()], "help /tp")
        .unwrap()
        .unwrap();
    assert!(
        shown(&h).ends_with(&[
            "/tp [name]".into(),
            "  go somewhere".into(),
            "  name: a player".into()
        ]),
        "{:?}",
        shown(&h)
    );
    h.vm.command("help", 0, &["Time".into()], "help Time")
        .unwrap()
        .unwrap();
    assert!(shown(&h).ends_with(&[
        "/time [hh:mm]".into(),
        "  the time".into(),
        "  hh:mm: set it".into()
    ]));
    h.vm.command("help", 0, &["nope".into()], "help nope")
        .unwrap()
        .unwrap();
    assert_eq!(
        shown(&h).last().unwrap(),
        "No command /nope. /help lists them."
    );
    h.vm.command("help", 0, &[], "help").unwrap().unwrap();
    let all = shown(&h);
    assert!(
        all.iter()
            .any(|l| l.starts_with("/help <command> explains one"))
            && all.iter().any(|l| l.starts_with("/meet"))
    );

    // The drawn box: Tab completes what is typed, Enter sends it.
    let drawn = Harness::new(false);
    drawn.vm.load("client.luau", CHAT).unwrap();
    drawn.tick("slash");
    drawn.tick("tab");
    drawn.tick("enter");
    assert_eq!(
        *drawn.calls.borrow(),
        ["tp"],
        "sixm's own /tp when the server has none"
    );
}

#[test]
fn completed_whispers_reach_only_the_selected_player_and_sender() {
    let roster = r##"
        people = {{id=1,name="Me"}, {id=2,name="Al"}, {id=3,name="Al Bo"},
                  {id=4,name="#3"}, {id=5,name="@a"}, {id=6,name="2"}}
        function me() return people[1] end
        function players() return people end
        function player(id) return people[id] end
    "##;
    let h = Harness::new(true);
    h.vm.load("fixture", roster).unwrap();
    h.vm.load("client", CHAT).unwrap();
    assert!(h.vm.fire_net("chat:suggestions", None, &[json!([{"name":"move","help":"move"}])]).is_empty());
    h.tick("t");
    let tab = |line: &str, step: usize| {
        h.nui("server-chat", json!({"action":"complete","text":line,"step":step}))
            ["text"].as_str().unwrap().to_owned()
    };
    let server = Vm::new("chat", Limits::SERVER, |_| {}).unwrap();
    server.load("roster", roster).unwrap();
    server.load("capture", r#"
        function set_interval() end
        function now() return 0 end
        function net.emit(id, event, m)
            if event == "chat:add" then table.insert(sent, {id, m.kind, m.text}) end
        end
    "#).unwrap();
    server.load("server", include_str!("../../../apps/sixm-server/resources/chat/server.luau")).unwrap();
    for cmd in ["w", "whisper", "msg"] {
        let line = format!("{}hello  there", tab(&format!("/{cmd} Al"), 1));
        let raw = &line[1..];
        let args: Vec<String> = raw.split_whitespace().skip(1).map(str::to_owned).collect();
        server.load("reset", "sent = {}").unwrap();
        server.command(cmd, 1, &args, raw).unwrap().unwrap();
        assert_eq!(server.eval("return sent").unwrap(),
            json!([[3,"whisper","hello  there"], [1,"whisper","hello  there"]]));
    }
    for cmd in ["w", "tp", "move"] {
        for (name, id) in [("#3", 4), ("@a", 5), ("2", 6)] {
            assert_eq!(tab(&format!("/{cmd} {name}"), 0), format!("/{cmd} #{id} "));
            if cmd != "w" {
                assert_eq!(tab(&format!("/{cmd} #2 {name}"), 0), format!("/{cmd} #2 #{id} "));
            }
        }
    }
    server.load("leave", "people[3] = nil; sent = {}").unwrap();
    server.command("w", 1, &[], "w #3 secret").unwrap().unwrap();
    assert_eq!(server.eval("return #sent == 1 and sent[1][1] == 1").unwrap(), json!(true));
}
