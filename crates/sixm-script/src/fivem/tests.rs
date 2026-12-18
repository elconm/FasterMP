use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::{Value, Variadic};
use serde_json::json;

use super::*;
use crate::to_json;

const MANIFEST_TEXT: &str = r#"
fx_version "cerulean"
game { 'gta5' }
lua54 'yes'
author 'someone'
version '1.2.3'
files {
    "ui/*.png",
    "ui/index.html"
}
ui_page "ui/index.html"
shared_script 'config.lua'
client_scripts { 'a.lua', 'b.lua' }
server_script { "s.lua" }
server_export "Lock"
exports { 'One', 'Two' }
my_data 'thing' { some = 'table' }
"#;

type Said = Rc<RefCell<Vec<(String, Vec<Json>)>>>;

/// A VM with FiveM's side on, its messages kept.
fn vm(server: bool, info: &Info) -> (Vm, Said) {
    vm_named("radar", server, info, None)
}

/// The same, a resource of another name, found by the others in `calls`.
fn vm_named(name: &str, server: bool, info: &Info, calls: Option<&crate::Calls>) -> (Vm, Said) {
    let vm = Vm::new(
        name,
        Limits {
            memory: 64 << 20,
            per_call: Duration::from_millis(500),
        },
        |_| {},
    )
    .unwrap();
    if let Some(calls) = calls {
        vm.join(calls);
    }
    let said: Said = Default::default();
    let s = said.clone();
    if server {
        vm.function("net", "emit", move |lua, (to, name, args): (i64, String, Variadic<Value>)| {
            s.borrow_mut().push((format!("net {to} {name}"), to_json(lua, args)?));
            Ok(())
        })
        .unwrap();
        vm.function("", "players", |lua, ()| to_lua(lua, &json!([{"id": 3, "name": "p"}]))).unwrap();
        vm.function("", "player", |lua, id: u32| {
            let record = match id {
                3 => json!({"id": 3, "name": "p", "key": "ab", "ping": 48, "pos": {"x": 1, "y": 2, "z": 3}}),
                // Signed in with Fluxer, and two accounts that are not a plain run of digits.
                4 => json!({"id": 4, "name": "q", "key": "cd", "fluxer": {"id": "1234567890123456789", "username": "q", "name": "Q"}}),
                5 => json!({"id": 5, "name": "r", "key": "ef", "fluxer": {"id": "12:34", "username": "r", "name": "R"}}),
                6 => json!({"id": 6, "name": "s", "key": "gh", "fluxer": {"id": "", "username": "s", "name": "S"}}),
                _ => Json::Null,
            };
            to_lua(lua, &record)
        })
        .unwrap();
        vm.function("", "is_admin", |_, id: i64| Ok(id == 3)).unwrap();
        vm.function("", "kick", |_, _: Value| Ok(true)).unwrap();
        vm.set("SERVER", true).unwrap();
    } else {
        vm.function("net", "emit", move |lua, (name, args): (String, Variadic<Value>)| {
            s.borrow_mut().push((format!("net {name}"), to_json(lua, args)?));
            Ok(())
        })
        .unwrap();
        vm.function("", "me", |lua, ()| to_lua(lua, &json!({"id": 7, "name": "me"}))).unwrap();
        vm.function("", "players", |lua, ()| to_lua(lua, &json!([{"id": 7, "name": "me"}]))).unwrap();
        vm.function("", "player", |lua, id: u32| to_lua(lua, &if id == 7 { json!({"id": 7, "name": "me"}) } else { Json::Null })).unwrap();
        let s = said.clone();
        vm.function("ui", "notify", move |_, (text, _): (String, Value)| {
            s.borrow_mut().push(("notice".into(), vec![text.into()]));
            Ok(())
        })
        .unwrap();
        vm.function("input", "overlay_busy", |_, ()| Ok(false)).unwrap();
        vm.function("input", "has_key", |_, k: String| Ok(k == "f5")).unwrap();
        vm.function("input", "pressed", |lua, k: String| Ok(lua.named_registry_value::<Option<String>>("pressed")? == Some(k))).unwrap();
        vm.function("input", "down", |lua, k: String| Ok(lua.named_registry_value::<Option<String>>("pressed")? == Some(k))).unwrap();
        vm.set("CLIENT", true).unwrap();
    }
    let s = said.clone();
    vm.function("__fivem", "others", move |lua, (name, args): (String, Variadic<Value>)| {
        s.borrow_mut().push((format!("others {name}"), to_json(lua, args)?));
        Ok(())
    })
    .unwrap();
    let s = said.clone();
    vm.function("__fivem", "others_except", move |lua, (except, name, args): (String, String, Variadic<Value>)| {
        s.borrow_mut().push((format!("except {except} {name}"), to_json(lua, args)?));
        Ok(())
    })
    .unwrap();
    vm.enable_fivem(info).unwrap();
    (vm, said)
}

fn run_for(vm: &Vm, ms: u64) -> Vec<String> {
    let (start, mut errors) = (Instant::now(), Vec::new());
    while start.elapsed() < Duration::from_millis(ms) {
        errors.extend(vm.fire("tick", &[]));
        errors.extend(vm.tick());
        std::thread::sleep(Duration::from_millis(1));
    }
    errors
}

#[test]
fn a_manifest_is_read_in_order() {
    let m = Manifest::read(MANIFEST_TEXT).unwrap();
    assert_eq!(m.one("fx_version"), Some("cerulean"));
    assert_eq!(m.one("ui_page"), Some("ui/index.html"));
    assert_eq!(m.list("file"), ["ui/*.png", "ui/index.html"]);
    assert_eq!(m.scripts("client"), ["config.lua", "a.lua", "b.lua"]);
    assert_eq!(m.scripts("server"), ["config.lua", "s.lua"]);
    assert_eq!(m.info("server").exports, ["Lock"]);
    assert_eq!(m.info("client").exports, ["One", "Two"]);
    assert!(Manifest::read("while true do end").unwrap_err().contains("took longer"));
    assert!(Manifest::read("this is not lua").is_err());
}

#[test]
fn file_patterns_stay_in_their_folder() {
    for (p, s, yes) in [
        ("ui/*.png", "ui/a.png", true),
        ("ui/*.png", "ui/sub/a.png", false),
        ("ui/**/*.png", "ui/sub/deep/a.png", true),
        ("ui/**/*.png", "ui/a.png", true),
        ("**/*.lua", "a.lua", true),
        ("*.lua", "x/a.lua", false),
        ("A.lua", "a.lua", true),
        ("**", "x/y", true),
    ] {
        assert_eq!(matches(p, s), yes, "{p} {s}");
    }
}

#[test]
fn remove_only_the_registered_listener() {
    let (vm, _) = vm(true, &Info::default());
    vm.load_fivem(
        "listeners.lua",
        r#"
        local seen = ""
        local function f() seen = seen .. "F" end
        local first = AddEventHandler("order", f)
        local middle = AddEventHandler("order", function() seen = seen .. "G" end)
        local last = RegisterNetEvent("order", f)
        local function check(expected)
            seen = ""
            TriggerEvent("order")
            assert(seen == expected)
        end
        check("FGF")
        RemoveEventHandler(last)
        check("FG")
        RemoveEventHandler(last)
        check("FG")
        RemoveEventHandler(first)
        check("G")
        RemoveEventHandler(middle)
        check("")
        "#,
    )
    .unwrap();
}

#[test]
fn cfx_words_become_luau_and_lines_stay() {
    assert_eq!(joaat("adder"), -1_216_765_807);
    let (out, _) = translate("local a <const> = `adder` -- `x`\nlocal s = 'a `b`' .. [[ `c`\n ]]\nif a <b then end");
    assert_eq!(out, "local a  = (-1216765807) -- `x`\nlocal s = 'a `b`' .. [[ `c`\n ]]\nif a <b then end");
}

#[test]
fn nested_events_keep_their_own_cancellation() {
    for server in [false, true] {
        let (vm, said) = vm(server, &Info::default());
        vm.load_fivem(
            "nested.lua",
            r#"
            AddEventHandler("inner", function(stop) if stop then CancelEvent() end end)
            AddEventHandler("outer", function(stop)
                if stop then CancelEvent() end
                inner_ok = TriggerEvent("inner", not stop)
                inner_stop = WasEventCanceled()
            end)
            for _, stop in ipairs({true, false}) do
                assert(TriggerEvent("outer", stop) == (not stop))
                assert(WasEventCanceled() == stop)
                assert(inner_ok == stop and inner_stop == (not stop))
            end
            AddEventHandler("later", function() Wait(0); CancelEvent(); resumed = true end)
            assert(TriggerEvent("later") and not WasEventCanceled())
            "#,
        )
        .unwrap();
        assert_eq!(said.borrow().len(), 5);
        assert!(run_for(&vm, 10).is_empty());
        assert_eq!(vm.eval("return resumed").unwrap(), json!(true));
        vm.load_fivem("clean.lua", "assert(TriggerEvent('clean') and not WasEventCanceled())").unwrap();
    }
}

#[test]
fn get_player_ping_is_the_players_ping() {
    let (vm, _said) = vm(true, &Info::default());
    vm.load_fivem("ping.lua", "known, by_text, stranger = GetPlayerPing(3), GetPlayerPing('3'), GetPlayerPing(9)").unwrap();
    assert_eq!(vm.eval("return {known, by_text, stranger}").unwrap(), json!([48, 48, 0]), "nil is 0, as FiveM");
}

#[test]
fn threads_wait_and_handlers_have_a_source() {
    let (vm, said) = vm(true, &Info::default());
    vm.load_fivem(
        "s.lua",
        r#"
        steps = {}
        Citizen.CreateThread(function() for i = 1, 3 do steps[#steps + 1] = i; Wait(5) end end)
        CreateThread(function() error("broken") end)
        RegisterNetEvent("hello")
        AddEventHandler("hello", function(pos, list)
            local _source = source
            Wait(1)
            TriggerClientEvent("back", _source, #(pos - vector3(1, 2, 0)), type(pos), list[4], list[1] == nil)
        end)
        RegisterCommand("w", function(source, args) TriggerClientEvent("cmd", source, GetPlayerName(source), args[1], GetEntityCoords(GetPlayerPed(source))) end)
        AddEventHandler("playerDropped", function(reason) TriggerEvent("gone", source, reason) end)
        "#,
    )
    .unwrap();
    assert!(vm.listens("hello") && !vm.listens("gone"));
    let quiet = vm.fire_net("hello", Some(3), &[json!({"x": 1, "y": 2, "z": 4}), json!([null, null, "x", 1])]);
    assert!(quiet.is_empty(), "{quiet:?}");
    vm.command("w", 3, &["one".into()], "w one").unwrap().unwrap();
    // A departure with a reason still reaches playerDropped as the fixed "left".
    vm.fire("player_left", &[json!({"id": 3}), json!("timeout")]);
    let errors = run_for(&vm, 60);
    assert!(errors.len() == 1 && errors[0].contains("broken"), "{errors:?}");
    assert_eq!(vm.eval("return steps").unwrap(), json!([1, 2, 3]));
    let said = said.borrow();
    let find = |n: &str| said.iter().find(|(x, _)| x == n).map(|(_, a)| Json::from(a.clone())).unwrap_or_default();
    assert_eq!(find("net 3 back"), json!([4, "vector3", 1, true]));
    assert_eq!(find("net 3 cmd"), json!(["p", "one", {"x": 1, "y": 2, "z": 3}]));
    assert_eq!(find("others gone"), json!([3, "left"]));
}

#[test]
fn closed_kvp_searches_release_their_slots() {
    let vm = Vm::new("search", Limits { per_call: Duration::from_millis(500), ..Limits::CLIENT }, |_| {}).unwrap();
    vm.set("SERVER", true).unwrap();
    vm.function("__fivem", "kvp_keys", |_, ()| Ok(vec!["a1", "b1", "a2"])).unwrap();
    vm.enable_fivem(&Info::default()).unwrap();
    vm.load_fivem(
        "search.lua",
        r#"
        local a, b = StartFindKvp("a"), StartFindKvp("b")
        assert(FindKvp(a) == "a1")
        EndFindKvp(a)
        local c = StartFindKvp("a")
        EndFindKvp(a)
        assert(FindKvp(a) == nil and FindKvp(b) == "b1")
        assert(FindKvp(c) == "a1" and FindKvp(c) == "a2" and FindKvp(c) == nil)
        EndFindKvp(b)
        EndFindKvp(c)
        "#,
    )
    .unwrap();

    let scan = || {
        vm.load_fivem("repeat.lua", "for i = 1, 4096 do EndFindKvp(StartFindKvp('z')) end").unwrap();
        vm.lua().gc_collect().unwrap();
        vm.lua().used_memory()
    };
    let warm = scan();
    // Allow allocator noise, but not thousands of retained empty tables.
    assert!(scan() < warm + 64 * 1024);
}

#[test]
fn the_games_side_has_keys_notices_and_kept_values() {
    let dir = std::env::temp_dir().join(format!("sixm-fivem-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("radar.json");
    let load = || {
        let (vm, said) = vm(
            false,
            &Info {
                meta: [("version".to_owned(), vec!["1.3".to_owned()])].into(),
                exports: vec!["Lock".into()],
                ..Default::default()
            },
        );
        // Kept values are the host's to give before the scripts: here after.
        (vm, said)
    };
    {
        let raw = Vm::new("radar", Limits::CLIENT, |_| {}).unwrap();
        raw.fivem_kvp(file.clone()).unwrap();
        raw.load("t", "__fivem.kvp_set('a', 'text'); __fivem.kvp_set('n', 3); __fivem.kvp_set('gone', 1); __fivem.kvp_set('gone', nil)").unwrap();
        let again = Vm::new("radar", Limits::CLIENT, |_| {}).unwrap();
        again.fivem_kvp(file.clone()).unwrap();
        assert_eq!(again.eval("return {__fivem.kvp_get('a'), __fivem.kvp_get('n'), #__fivem.kvp_keys()}").unwrap(), json!(["text", 3, 2]));
        assert!(again.load("t", "__fivem.kvp_set('big', string.rep('x', 2000000))").is_err());
        assert_eq!(again.eval("return #__fivem.kvp_keys()").unwrap(), json!(2));
    }
    let _ = std::fs::remove_dir_all(&dir);

    let (vm, said) = load();
    vm.load_fivem(
        "c.lua",
        r#"
        function Lock(a) return a + 1 end
        RegisterCommand("remote", function() TriggerServerEvent("pressed", GetPlayerServerId(PlayerId())) end)
        RegisterKeyMapping("remote", "Open", "keyboard", "F5")
        RegisterKeyMapping("remote2", "Open", "keyboard", "NOSUCH")
        SetNotificationTextEntry("STRING")
        AddTextComponentSubstringPlayerName("plate ~b~SET")
        DrawNotification(false, true)
        got = { GetResourceMetadata(GetCurrentResourceName(), "version"), exports.radar:Lock(4), tostring(vector2(1, 2).yx), #vector2(3, 4),
            json.encode({ vector3(1, 2, 3) }), json.decode("{no") == nil, ("x"):rep(2), type(_G.Lock) }
        TriggerEvent("chat:addMessage", { args = { "a", "b" } })
        "#,
    )
    .unwrap();
    assert_eq!(vm.eval("return got").unwrap(), json!(["1.3", 5, "vector2(2.000000, 1.000000)", 5, r#"[{"x":1,"y":2,"z":3}]"#, true, "xx", "function"]));
    assert!(run_for(&vm, 3).is_empty());
    vm.lua().set_named_registry_value("pressed", "f5").unwrap();
    vm.fire("tick", &[]);
    let said = said.borrow();
    assert!(said.contains(&("notice".into(), vec![json!("plate SET")])), "{said:?}");
    assert!(said.contains(&("net pressed".into(), vec![json!(7)])), "{said:?}");
    assert!(said.contains(&("others chat:add".into(), vec![json!({"kind": "system", "text": "a: b"})])), "{said:?}");
}

/// `GetConvar` and its kin read the settings the host gave the resource, and
/// give the script's own default for what is missing or not of the kind asked.
#[test]
fn convars_are_read_from_what_the_host_gave() {
    let convars = [
        ("name", "Corner"),
        ("cap", "12"),
        ("rate", "1.75"),
        ("on", "true"),
        ("off", "0"),
        ("word", "yes"),
        ("big", "1e999"),
        ("Mixed", "ON"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let info = Info {
        convars,
        ..Default::default()
    };
    for server in [true, false] {
        let (vm, _) = vm(server, &info);
        vm.load_fivem(
            "c.lua",
            r#"
            got = {
                GetConvar("name", "d"), GetConvar("missing", "d"), GetConvar("cap", "d"), GetConvar("NAME", "d"),
                GetConvarInt("cap", 0), GetConvarInt("rate", 0), GetConvarInt("name", 7), GetConvarInt("missing", 7), GetConvarInt("big", 3),
                GetConvarFloat("rate", 0), GetConvarFloat("name", 0.5), GetConvarFloat("missing", 0.5), GetConvarFloat("big", 0.25),
                GetConvarBool("on", false), GetConvarBool("off", true), GetConvarBool("word", true), GetConvarBool("missing", true),
                GetConvarBool("Mixed", false), GetConvarBool("cap", false),
            }
            "#,
        )
        .unwrap();
        let want = json!([
            "Corner", "d", "12", "d", 12, 1, 7, 7, 3, 1.75, 0.5, 0.5, 0.25, true, false, true,
            true, false, false
        ]);
        assert_eq!(vm.eval("return got").unwrap(), want, "server: {server}");
    }
    // A host that gave none: every call is the default, as before.
    let (vm, _) = vm(true, &Info::default());
    vm.load_fivem("c.lua", r#"got = { GetConvar("a", "d"), GetConvarInt("a", 4), GetConvarFloat("a", 1.5), GetConvarBool("a", true) }"#).unwrap();
    assert_eq!(vm.eval("return got").unwrap(), json!(["d", 4, 1.5, true]));
}

/// The info file an older host wrote has no settings: it still reads.
#[test]
fn an_info_file_without_convars_still_reads() {
    let old = r#"{"meta":{"version":["1"]},"exports":["A"]}"#;
    let info: Info = serde_json::from_str(old).unwrap();
    assert!(info.convars.is_empty() && info.exports == ["A"]);
    let new: Info = serde_json::from_str(
        &serde_json::to_string(&Info {
            convars: [("k".into(), "v".into())].into(),
            ..Default::default()
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(new.convars["k"], "v");
}

#[test]
fn a_fluxer_account_is_an_identifier_of_a_player_signed_in_with_it() {
    let (vm, _) = vm(true, &Info::default());
    vm.load_fivem(
        "i.lua",
        r#"
        got = {
            GetPlayerIdentifiers(3), GetPlayerIdentifiers(4), #GetPlayerIdentifiers(9),
            GetNumPlayerIdentifiers(3), GetNumPlayerIdentifiers(4), GetNumPlayerIdentifiers(9),
            GetPlayerIdentifier(4, 0), GetPlayerIdentifier(4, 1), GetPlayerIdentifier(4, 2) or false,
            GetPlayerIdentifier(3, 1) or false,
        }
        "#,
    )
    .unwrap();
    assert_eq!(
        vm.eval("return got").unwrap(),
        json!([
            ["license:ab"],
            ["license:cd", "fluxer:1234567890123456789"],
            0,
            1,
            2,
            0,
            "license:cd",
            "fluxer:1234567890123456789",
            false,
            false
        ])
    );
}

#[test]
fn an_identifier_is_found_by_type_past_the_first_entry() {
    let (vm, _) = vm(true, &Info::default());
    vm.load_fivem(
        "t.lua",
        r#"
        got = {
            GetPlayerIdentifierByType(4, "license"), GetPlayerIdentifierByType(4, "fluxer"),
            GetPlayerIdentifierByType(3, "license"), GetPlayerIdentifierByType(3, "fluxer") or false,
            GetPlayerIdentifierByType(4, "discord") or false, GetPlayerIdentifierByType(4, "flux") or false,
            GetPlayerIdentifierByType(9, "license") or false, GetPlayerIdentifierByType(9, "fluxer") or false,
        }
        "#,
    )
    .unwrap();
    assert_eq!(
        vm.eval("return got").unwrap(),
        json!([
            "license:cd",
            "fluxer:1234567890123456789",
            "license:ab",
            false,
            false,
            false,
            false,
            false
        ])
    );
}

/// The ban form is `fluxer:` and digits: nothing else is offered as that.
#[test]
fn only_a_plain_account_id_is_offered_as_an_identifier() {
    let (vm, _) = vm(true, &Info::default());
    vm.load_fivem(
        "o.lua",
        "got = { GetPlayerIdentifiers(5), GetPlayerIdentifiers(6) }",
    )
    .unwrap();
    assert_eq!(
        vm.eval("return got").unwrap(),
        json!([["license:ef"], ["license:gh"]])
    );
}

#[test]
fn what_is_missing_is_named() {
    let (vm, _) = vm(false, &Info::default());
    let src = r#"
        local function mine() end
        function mine.each(first, second) first(); second() end
        Other = function() end
        mine(); Other(); Wait(0)
        if (DoesNotExist(1)) then SetPedArmour(1, 2) end
        -- Commented(1)
        x.Field(1); y:Method(2)
    "#;
    assert_eq!(vm.fivem_missing([src].into_iter()), ["DoesNotExist", "SetPedArmour"]);
}

/// The check runs after the scripts, with no time limit: a resource's own
/// `__index` on its globals must not run in it. If it does, the thread spins
/// for the rest of the test run: it is left on purpose, as the timeout is the
/// only way to see a hang.
#[test]
fn what_is_missing_runs_none_of_the_scripts() {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (vm, _) = vm(false, &Info::default());
        let src = r#"
            local G = getmetatable(_G).__index
            setmetatable(_G, { __index = function(_, k) if k == "Zz" then while true do end end return G[k] end })
            if false then Zz() end
        "#;
        vm.load_fivem("a.lua", src).unwrap();
        let _ = done.send(vm.fivem_missing([src].into_iter()));
    });
    let missing = finished.recv_timeout(Duration::from_secs(10)).expect("the check ran the resource's own __index");
    assert_eq!(missing, ["Zz"]);
}

#[test]
fn a_caught_time_limit_gives_no_more_time() {
    let vm = Vm::new("r", Limits { memory: 8 << 20, per_call: Duration::from_millis(30) }, |_| {}).unwrap();
    let start = Instant::now();
    assert!(vm.load("t", "while true do pcall(function() while true do end end) end").is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
}

/// A FiveM resource of the server, running: its scripts loaded, then published.
fn running(calls: &crate::Calls, name: &str, exports: &[&str], script: &str) -> Rc<Vm> {
    let info = Info {
        meta: Default::default(),
        exports: exports.iter().map(|e| e.to_string()).collect(),
        convars: Default::default(),
    };
    let (vm, _) = vm_named(name, true, &info, Some(calls));
    vm.load_fivem("s.lua", script).unwrap();
    let vm = Rc::new(vm);
    calls.publish(&vm);
    vm
}

#[test]
fn exports_reach_the_other_resources_of_the_side() {
    let calls = crate::Calls::default();
    let garage = running(
        &calls,
        "garage",
        &["Lock"],
        r#"
        function Lock(plate) return "locked " .. plate end
        exports("count", function(n) return n + 1, "cars" end)
        exports("fails", function() error("no room") end)
        exports("two words", function() return 1 end)
        "#,
    );
    let radar = running(
        &calls,
        "radar",
        &[],
        "exports('mine', function() return 'own' end) early = exports.radar:mine()",
    );
    // Its own, before anything else is published.
    assert_eq!(radar.eval("return early").unwrap(), json!("own"));
    // An export of another resource: set with `exports(name, fn)`, or declared in its manifest.
    assert_eq!(
        radar.eval("return { exports.garage:count(4) }").unwrap(),
        json!([5, "cars"])
    );
    assert_eq!(
        radar.eval("return exports.garage:Lock('ab')").unwrap(),
        json!("locked ab")
    );
    assert_eq!(
        radar
            .eval("return exports['garage'].count(exports.garage, 1)")
            .unwrap(),
        json!(2)
    );
    // As in FiveM, what can't be answered is an error in the caller.
    let e = radar.eval("return exports.ghost:count(1)").unwrap_err();
    assert!(e.contains("ghost is not running"), "{e}");
    let e = radar.eval("return exports.garage:nothing()").unwrap_err();
    assert!(e.contains("garage provides no nothing"), "{e}");
    let e = radar.eval("return exports.garage:fails()").unwrap_err();
    assert!(e.contains("no room"), "{e}");
    assert_eq!(
        radar
            .eval("return pcall(function() return exports.garage:fails() end)")
            .unwrap(),
        json!(false)
    );
    // A name the others can't be given stays the resource's own, and it is said.
    assert_eq!(
        garage.eval("return exports.garage['two words']()").unwrap(),
        json!(1)
    );
    let said = garage.take_errors();
    assert!(
        said.iter()
            .any(|e| e.contains("two words") && e.contains("this resource only")),
        "{said:?}"
    );
    assert!(radar.eval("return exports.garage['two words']()").is_err());
    // A stopped resource is not called.
    calls.withdraw("garage");
    assert!(
        radar
            .eval("return exports.garage:count(1)")
            .unwrap_err()
            .contains("garage is not running")
    );
    // The plain names are not in a FiveM resource's globals: it has `exports`.
    assert_eq!(
        radar.eval("return provide == nil and call == nil").unwrap(),
        json!(true)
    );
}

#[test]
fn an_export_that_is_declared_but_not_defined_is_an_error_for_its_caller() {
    let calls = crate::Calls::default();
    let _garage = running(&calls, "garage", &["Lock"], "-- Lock is never defined");
    let radar = running(&calls, "radar", &[], "");
    let e = radar.eval("return exports.garage:Lock()").unwrap_err();
    assert!(e.contains("Lock is not defined"), "{e}");
}

/// The chat suggestions a resource passed on, in order, of `said`.
fn suggested(said: &Said, event: &str) -> Vec<Json> {
    let name = format!("others {event}");
    said.borrow().iter().filter(|(n, _)| *n == name).map(|(_, a)| a[0].clone()).collect()
}

#[test]
fn chat_suggestions_are_passed_on_and_taken_back_when_the_resource_stops() {
    let (vm, said) = vm(false, &Info::default());
    vm.load_fivem(
        "c.lua",
        r#"
        TriggerEvent("chat:addSuggestion", "/heal", "revive", { { name = "id" } })
        TriggerEvent("chat:addSuggestion", "heal", "again")
        TriggerEvent("chat:addSuggestion", "/gone", "x")
        TriggerEvent("chat:removeSuggestion", "/gone")
        TriggerEvent("chat:removeSuggestion", "/never-added")
        -- Unusable names still reach ordinary listeners, not chat.
        TriggerEvent("chat:addSuggestion", "")
        TriggerEvent("chat:addSuggestion", 5)
        TriggerEvent("chat:addSuggestion", string.rep("x", 49))
        "#,
    )
    .unwrap();
    // Ordinary events preserve the args, and the same canonical name
    // counts once for stopping even if the script used two spellings.
    assert_eq!(suggested(&said, "chat:addSuggestion"), [json!("/heal"), json!("heal"), json!("/gone")]);
    assert_eq!(suggested(&said, "chat:removeSuggestion"), [json!("/gone"), json!("/never-added")]);
    let invalid = said.borrow().iter()
        .filter(|(n, _)| n == "except chat chat:addSuggestion").count();
    assert_eq!(invalid, 3);
    said.borrow_mut().clear();
    assert!(vm.fire("resource_stopping", &[]).is_empty());
    let mut back = suggested(&said, "chat:removeSuggestion");
    back.sort_by_key(|n| n.as_str().unwrap().to_owned());
    assert_eq!(back, [json!("heal")], "what was removed before is not removed again");
}

#[test]
fn a_resource_passes_on_no_more_than_256_chat_suggestions_at_a_time() {
    let (vm, said) = vm(false, &Info::default());
    vm.load_fivem(
        "c.lua",
        r#"
        for i = 1, 300 do TriggerEvent("chat:addSuggestion", "c" .. i, "x") end
        -- Every frame for hours: the same ones again add nothing.
        for _ = 1, 5 do for i = 1, 300 do TriggerEvent("chat:addSuggestion", "c" .. i, "x") end end
        "#,
    )
    .unwrap();
    let passed = suggested(&said, "chat:addSuggestion");
    // 256 new ones, then each of the 256 again 5 times (few enough for a slow runner's 500 ms); none of the 44 over.
    assert_eq!(passed.len(), 256 + 5 * 256);
    assert!(!passed.contains(&json!("c257")));
    assert!(said.borrow().iter().any(|(n, args)| n == "except chat chat:addSuggestion"
        && args.first() == Some(&json!("c257"))));
    // Taking one back frees a place.
    vm.load_fivem("d.lua", r#"TriggerEvent("chat:removeSuggestion", "c1"); TriggerEvent("chat:addSuggestion", "c300", "x")"#).unwrap();
    assert_eq!(suggested(&said, "chat:addSuggestion").last(), Some(&json!("c300")));
    said.borrow_mut().clear();
    assert!(vm.fire("resource_stopping", &[]).is_empty());
    assert_eq!(suggested(&said, "chat:removeSuggestion").len(), 256, "all it had, and no more");
}

#[test]
fn a_server_resource_keeps_no_chat_suggestions_for_the_games() {
    // On the server the event only reaches the other server scripts, as any
    // other event does; there is nothing on a player's game to take back.
    let (vm, said) = vm(true, &Info::default());
    vm.load_fivem("s.lua", r#"TriggerEvent("chat:addSuggestion", "/heal", "revive")"#).unwrap();
    assert_eq!(suggested(&said, "chat:addSuggestion"), [json!("/heal")]);
    said.borrow_mut().clear();
    assert!(vm.fire("resource_stopping", &[]).is_empty());
    assert!(suggested(&said, "chat:removeSuggestion").is_empty());
}

#[test]
fn cfx_hashes_are_case_insensitive_and_only_translate_complete_literals() {
    let src = r#"local h = @AdDeR@
local empty = @@
local quoted = "'@adder@'" .. '"@adder@"'
local long = [=[@adder@ "nested 'quote'"]=]
--[==[@adder@]==]
-- @adder@
local interpolation = @{value}@
local partial = @adder"#.replace('@', "\u{60}");
    let expected = src.replacen("@AdDeR@".replace('@', "\u{60}").as_str(), "(-1216765807)", 1)
        .replacen("@@".replace('@', "\u{60}").as_str(), "(0)", 1);
    assert_eq!(translate(&src).0, expected);
    for server in [false, true] {
        let (vm, _) = vm(server, &Info::default());
        let script = "assert(@ADDER@ == -1216765807); assert(@@ == 0)".replace('@', "\u{60}");
        vm.load_fivem("hash.lua", &script).unwrap();
    }
}
#[test]
fn quoted_hash_like_text_survives_lua_newline_escapes() {
    let bt = '\u{60}';
    let source = format!(
        "local a = \"a\\z \r\n \t {bt}adder{bt}\"\r\nlocal b = 'b\\\r\n{bt}adder{bt}'\r\nlocal c = {bt}ADDER{bt}"
    );
    let expected = format!(
        "local a = \"a\\z \r\n \t {bt}adder{bt}\"\r\nlocal b = 'b\\\r\n{bt}adder{bt}'\r\nlocal c = (-1216765807)"
    );
    assert_eq!(translate(&source).0, expected);
    for server in [false, true] {
        let (vm, _) = vm(server, &Info::default());
        let assertions = format!("\nassert(a == 'a{bt}adder{bt}' and b == 'b\\n{bt}adder{bt}' and c == -1216765807)");
        vm.load_fivem("hash.lua", &(source.clone() + &assertions)).unwrap();
    }
}
#[test]
fn line_comments_end_at_lf_crlf_or_cr() {
    let bt = '\u{60}';
    for end in ["\n", "\r\n", "\r"] {
        let source = format!("-- {bt}in_comment{bt}{end}local h = {bt}adder{bt}");
        assert_eq!(translate(&source).0, format!("-- {bt}in_comment{bt}{end}local h = (-1216765807)"));
    }
}

#[test]
fn distances_are_measured_and_the_height_is_optional() {
    for server in [false, true] {
        let (vm, _) = vm(server, &Info::default());
        vm.load_fivem(
            "d.lua",
            r#"
            got = {
                GetDistanceBetweenCoords(0, 0, 0, 3, 4, 12, true),
                GetDistanceBetweenCoords(0, 0, 0, 3, 4, 12, false),
                GetDistanceBetweenCoords(0, 0, 0, 3, 4, 12),
                GetDistanceBetweenCoords(-1.5, 2, 3, -1.5, 2, 3, true),
                Vdist(1, 2, 3, 3, 5, 9),
                Vdist2(1, 2, 3, 3, 5, 9),
                Vdist2(0.5, 0.5, 0.5, 1, 1, 1),
            }
            "#,
        )
        .unwrap();
        assert_eq!(
            vm.eval("return got").unwrap(),
            json!([13, 5, 5, 0, 7, 49, 0.75])
        );
    }
}

#[test]
fn distances_and_ranges_refuse_what_is_not_a_number() {
    let (vm, _) = vm(true, &Info::default());
    for call in [
        "GetDistanceBetweenCoords(0, 0, 0, 1, 1, '1', true)",
        "GetDistanceBetweenCoords(vector3(0, 0, 0), vector3(1, 1, 1), true)",
        "Vdist(0, 0, 0, 1, 1)",
        "Vdist2(nil, 0, 0, 1, 1, 1)",
        "GetRandomIntInRange(1)",
        "GetRandomIntInRange('1', 5)",
        "GetRandomFloatInRange(0, {})",
    ] {
        let e = vm.load_fivem("bad.lua", call).unwrap_err();
        assert!(e.contains("must be a number"), "{call}: {e}");
    }
    let e = vm
        .load_fivem("bad.lua", "Vdist(0, 0, 0, 1, 1)")
        .unwrap_err();
    assert!(e.contains("Vdist: argument 6"), "{e}");
}

#[test]
fn random_numbers_stay_in_their_range() {
    for server in [false, true] {
        let (vm, _) = vm(server, &Info::default());
        vm.load_fivem(
            "r.lua",
            r#"
            local seen, ok = {}, true
            for _ = 1, 1000 do
                local n = GetRandomIntInRange(3, 6)
                seen[n] = true
                ok = ok and n % 1 == 0 and n >= 3 and n < 6
                local f = GetRandomFloatInRange(-2.5, 2.5)
                ok = ok and f >= -2.5 and f < 2.5
                local m = GetRandomIntInRange(-4, -2)
                ok = ok and m >= -4 and m < -2
            end
            got = { ok, seen[3] == true, seen[4] == true, seen[5] == true, seen[6] == nil,
                GetRandomIntInRange(7, 7), GetRandomFloatInRange(1.5, 1.5),
                GetRandomIntInRange(9, 2), GetRandomFloatInRange(9, 2) }
            "#,
        )
        .unwrap();
        assert_eq!(
            vm.eval("return got").unwrap(),
            json!([true, true, true, true, true, 7, 1.5, 9, 9])
        );
    }
}

#[test]
fn a_player_id_that_is_nobody_finds_nobody() {
    // FiveM scripts pass -1, 0 or nil for "nobody". The host's `player` takes
    // only whole numbers from 0, so those must not reach it and raise.
    let (server, _) = vm(true, &Info::default());
    server.load_fivem("s.lua", "").unwrap();
    let found = server.eval(
        r#"local at = GetEntityCoords(0)
        return {GetPlayerName(-1) == nil, GetPlayerPed(-1), GetPlayerPed(1.5), DoesEntityExist(0),
            at.x == 0 and at.y == 0 and at.z == 0, GetPlayerName("x") == nil, GetPlayerName(3)}"#,
    );
    assert_eq!(found.unwrap(), json!([true, 0, 0, false, true, true, "p"]));
    let (client, _) = vm(false, &Info::default());
    client.load_fivem("c.lua", "").unwrap();
    let found = client.eval(
        r#"return {GetPlayerFromServerId(-1), GetPlayerFromServerId("x"), NetworkIsPlayerActive(-1),
            GetPlayerName(-1), GetPlayerFromServerId(7)}"#,
    );
    assert_eq!(found.unwrap(), json!([-1, -1, false, "**Invalid**", 7]));
}
