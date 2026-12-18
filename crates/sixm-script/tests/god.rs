use serde_json::{Value as Json, json};
use sixm_script::{Limits, Vm};

const SERVER: &str = include_str!("../../../apps/sixm-server/resources/god/server.luau");
const CLIENT: &str = include_str!("../../../apps/sixm-server/resources/god/client.luau");

/// The god script with three players: 1 is an admin (while `admin` holds),
/// 2 is not. `sent` has every event sent, `{to, event, value}`; `later` the
/// last timeout asked for.
fn server() -> Vm {
    let vm = Vm::new("god", Limits::SERVER, |_| {}).unwrap();
    vm.load(
        "fixture",
        r#"
        sent, admin, gone, clock = {}, true, {}, 0
        names = {"Ann", "Bob", "Cat"}
        spots = {{x=0, y=0, z=0}, {x=50, y=0, z=0}, {x=10, y=0, z=0}}
        function player(id) if (id == 1 or id == 2 or id == 3) and not gone[id] then return {id=id, name=names[id], pos=spots[id]} end return nil end
        function players() local o = {} for id = 1, 3 do local p = player(id) if p then table.insert(o, p) end end return o end
        function now() return clock end
        function is_admin(id) return id == 0 or (id == 1 and admin) end
        function set_interval(_, f) every_second = f end
        function set_timeout(ms, f) assert(ms == 5000); later = f end
        function net.emit(to, event, value) table.insert(sent, {to, event, value}) end
    "#,
    )
    .unwrap();
    vm.load("server.luau", SERVER).unwrap();
    vm
}

/// What `/god <args>` from `src` sent: the god events, then the chat lines.
fn god(vm: &Vm, src: u32, args: &str) -> (Json, Json) {
    clear(vm);
    let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
    vm.command("god", src, &args, "god").unwrap().unwrap();
    sent(vm)
}

/// The chat lines after the game of `src` answers.
fn answer(vm: &Vm, src: u32, on: bool, could: bool) -> Json {
    clear(vm);
    assert!(
        vm.fire_net("god:done", Some(src), &[json!(on), json!(could)])
            .is_empty()
    );
    sent(vm).1
}

/// `/god <args>` from player 1, and their game's answer that it could.
fn switch(vm: &Vm, args: &str) -> (Json, Json) {
    let (sets, lines) = god(vm, 1, args);
    assert_eq!(lines, empty(), "nothing said before the game answers");
    let on = sets[0][1].as_bool().unwrap();
    (sets, answer(vm, 1, on, true))
}

fn clear(vm: &Vm) {
    vm.load("clear", "sent = {}").unwrap();
}

fn sent(vm: &Vm) -> (Json, Json) {
    let sets = vm
        .eval(r#"local o = {} for _, s in sent do if s[2] == "god:set" then table.insert(o, {s[1], s[3]}) end end return o"#)
        .unwrap();
    let lines = vm
        .eval(r#"local o = {} for _, s in sent do if s[2] == "chat:add" then table.insert(o, s[3].text) end end return o"#)
        .unwrap();
    (sets, lines)
}

fn empty() -> Json {
    json!({})
}

#[test]
fn only_admins_may_use_it_and_it_is_restricted() {
    let vm = server();
    let info = vm.command_info("god").unwrap();
    assert!(info.restricted);
    assert_eq!(info.usage, "/god [on|off]");
    let (sets, lines) = god(&vm, 2, "on");
    assert_eq!(sets, empty(), "a player who isn't an admin gets nothing");
    assert_eq!(lines, json!(["Admin access required."]));
    let (sets, _) = god(&vm, 2, "");
    assert_eq!(sets, empty());
    // An answer nobody asked for says nothing and changes nothing.
    assert_eq!(answer(&vm, 2, true, true), empty());
    assert!(vm.fire_net("god:hello", Some(2), &[]).is_empty());
    assert_eq!(sent(&vm), (empty(), empty()));
    // The console has no character.
    assert_eq!(god(&vm, 0, "on"), (empty(), empty()));
    // Nor does a player the server doesn't have.
    assert_eq!(god(&vm, 9, "on"), (empty(), empty()));
}

#[test]
fn an_admin_switches_it_on_and_off() {
    let vm = server();
    assert_eq!(
        switch(&vm, ""),
        (
            json!([[1, true]]),
            json!(["God mode is on: you can't be hurt."])
        )
    );
    assert_eq!(
        switch(&vm, ""),
        (json!([[1, false]]), json!(["God mode is off."]))
    );
    assert_eq!(switch(&vm, "ON").0, json!([[1, true]]));
    assert_eq!(switch(&vm, "on").0, json!([[1, true]]), "on stays on");
    assert_eq!(switch(&vm, "off").0, json!([[1, false]]));
    assert_eq!(switch(&vm, "off").0, json!([[1, false]]), "off stays off");
    assert_eq!(
        god(&vm, 1, "maybe"),
        (empty(), json!(["Usage: /god [on|off]"]))
    );
}

#[test]
fn an_older_game_or_no_answer_is_not_taken_for_god_mode() {
    let vm = server();
    god(&vm, 1, "on");
    assert_eq!(
        answer(&vm, 1, false, true),
        empty(),
        "an answer to something else"
    );
    assert_eq!(
        answer(&vm, 1, true, false),
        json!(["Your game can't do god mode: update FasterMP."])
    );
    assert_eq!(answer(&vm, 1, true, true), empty(), "answered already");
    // It was never on: the next /god asks for it again.
    assert_eq!(god(&vm, 1, "").0, json!([[1, true]]));
    clear(&vm);
    vm.load("wait", "later()").unwrap();
    assert_eq!(
        sent(&vm).1,
        json!(["God mode on was requested, but your game hasn't confirmed it yet."])
    );
    // A late timeout from an earlier /god says nothing about a newer one.
    god(&vm, 1, "off");
    vm.load("keep", "first = later").unwrap();
    god(&vm, 1, "on");
    clear(&vm);
    vm.load("wait", "first()").unwrap();
    assert_eq!(sent(&vm), (empty(), empty()));
    assert_eq!(
        answer(&vm, 1, true, true),
        json!(["God mode is on: you can't be hurt."])
    );
    vm.load("wait", "later()").unwrap();
    assert_eq!(
        sent(&vm),
        (empty(), json!(["God mode is on: you can't be hurt."])),
        "answered: no timeout line"
    );
}

#[test]
fn it_goes_when_they_stop_being_an_admin_or_leave() {
    let vm = server();
    switch(&vm, "on");
    vm.load("tick", "sent = {}; every_second()").unwrap();
    assert_eq!(
        sent(&vm),
        (empty(), empty()),
        "still an admin: nothing changes"
    );
    vm.load("tick", "sent = {}; admin = false; every_second()")
        .unwrap();
    assert_eq!(
        sent(&vm),
        (
            json!([[1, false]]),
            json!(["God mode is off: you are not an admin now."])
        )
    );
    vm.load("tick", "sent = {}; admin = true; every_second()")
        .unwrap();
    assert_eq!(
        sent(&vm),
        (empty(), empty()),
        "made an admin again, it stays off"
    );

    // Left: forgotten, so a new player with the number starts without it.
    switch(&vm, "on");
    assert!(vm.fire("player_left", &[json!({"id": 1})]).is_empty());
    clear(&vm);
    assert!(vm.fire_net("god:hello", Some(1), &[]).is_empty());
    assert_eq!(sent(&vm), (empty(), empty()));
    assert_eq!(
        god(&vm, 1, "").0,
        json!([[1, true]]),
        "a toggle starts from off"
    );
}

#[test]
fn a_restarted_game_is_told_again_and_a_stop_turns_it_off() {
    let vm = server();
    clear(&vm);
    assert!(vm.fire_net("god:hello", Some(1), &[]).is_empty());
    assert_eq!(
        sent(&vm),
        (empty(), empty()),
        "nothing to tell when it is off"
    );
    switch(&vm, "on");
    clear(&vm);
    assert!(vm.fire_net("god:hello", Some(1), &[]).is_empty());
    assert_eq!(sent(&vm).0, json!([[1, true]]));
    assert_eq!(answer(&vm, 1, true, true), empty(), "said once already");
    clear(&vm);
    assert!(vm.fire("resource_stopping", &[]).is_empty());
    assert_eq!(sent(&vm).0, json!([[1, false]]));
}

#[test]
fn the_game_answers_once_it_has_done_it_and_says_when_it_cant() {
    let fixture = r#"
        asked, said, state = {}, {}, false
        function net.emit(...) table.insert(said, {...}) end
    "#;
    let vm = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    vm.load("fixture", fixture).unwrap();
    vm.load(
        "game",
        "function god(on) table.insert(asked, on) end function god_state() return state end",
    )
    .unwrap();
    vm.load("client.luau", CLIENT).unwrap();
    assert!(vm.fire("resource_started", &[json!("god")]).is_empty());
    assert_eq!(vm.eval("return said").unwrap(), json!([["god:hello"]]));
    let said = || vm.eval("return #said").unwrap();
    assert!(vm.fire_net("god:set", None, &[json!(true)]).is_empty());
    assert!(vm.fire("tick", &[]).is_empty());
    assert_eq!(said(), json!(1), "asked, not done yet: no answer");
    vm.load("applied", "state = true").unwrap();
    assert!(vm.fire("tick", &[]).is_empty());
    assert!(vm.fire("tick", &[]).is_empty());
    assert_eq!(
        vm.eval("return {#said, said[2]}").unwrap(),
        json!([2, ["god:done", true, true]]),
        "answered once"
    );
    for value in [json!(false), json!("yes")] {
        assert!(vm.fire_net("god:set", None, &[value]).is_empty());
    }
    // Still pending (an off the game failed to do): no answer.
    vm.load("pending", "state = nil").unwrap();
    assert!(vm.fire("tick", &[]).is_empty());
    assert_eq!(said(), json!(2), "not done: no answer");
    vm.load("applied", "state = false").unwrap();
    assert!(vm.fire("tick", &[]).is_empty());
    assert_eq!(
        vm.eval("return asked").unwrap(),
        json!([true, false, false]),
        "only true is on"
    );
    assert_eq!(
        vm.eval("return {#said, said[3]}").unwrap(),
        json!([3, ["god:done", false, true]])
    );

    let old = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    old.load("fixture", fixture).unwrap();
    old.load("client.luau", CLIENT).unwrap();
    assert!(old.fire_net("god:set", None, &[json!(true)]).is_empty());
    assert!(old.fire("tick", &[]).is_empty());
    assert_eq!(
        old.eval("return said").unwrap(),
        json!([["god:done", true, false]]),
        "too old: it says so"
    );
}

/// What `/clearwanted` from `src` sent: who was asked to clear, then the chat lines.
fn clear_wanted(vm: &Vm, src: u32) -> (Json, Json) {
    clear(vm);
    vm.command("clearwanted", src, &[], "god").unwrap().unwrap();
    asked_to_clear(vm)
}

fn asked_to_clear(vm: &Vm) -> (Json, Json) {
    let asked = vm
        .eval(r#"local o = {} for _, s in sent do if s[2] == "wanted:clear" then table.insert(o, s[1]) end end return o"#)
        .unwrap();
    (asked, sent(vm).1)
}

/// The chat lines after the game of `src` answers `/clearwanted`.
fn cleared(vm: &Vm, src: u32, args: &[Json]) -> Json {
    clear(vm);
    assert!(vm.fire_net("wanted:cleared", Some(src), args).is_empty());
    sent(vm).1
}

#[test]
fn clearwanted_is_for_admins_and_says_what_the_game_could_do() {
    let vm = server();
    let info = vm.command_info("clearwanted").unwrap();
    assert!(info.restricted);
    assert_eq!(info.usage, "/clearwanted");
    assert_eq!(
        clear_wanted(&vm, 2),
        (empty(), json!(["Admin access required."]))
    );
    assert_eq!(
        clear_wanted(&vm, 0),
        (empty(), empty()),
        "the console has no character"
    );
    assert_eq!(clear_wanted(&vm, 9), (empty(), empty()));
    assert_eq!(
        clear_wanted(&vm, 1),
        (json!([1]), empty()),
        "said once the game answers"
    );
    assert_eq!(
        cleared(&vm, 1, &[json!(true)]),
        json!(["Clearing your wanted level: the police back off in a moment."])
    );
    assert_eq!(
        cleared(&vm, 1, &[json!(false)]),
        json!(["Your wanted level can only be cleared in free roam."])
    );
    assert_eq!(
        cleared(&vm, 1, &[json!(false), json!("old")]),
        json!(["Your game can't clear your wanted level: update FasterMP."])
    );
    assert_eq!(
        cleared(&vm, 2, &[json!(true)]),
        empty(),
        "not an admin: nothing said"
    );
}

#[test]
fn the_game_clears_its_stars_when_told_and_an_old_one_says_it_cant() {
    let fixture = r#"
        said, calls, could = {}, 0, true
        function net.emit(...) table.insert(said, {...}) end
    "#;
    let vm = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    vm.load("fixture", fixture).unwrap();
    vm.load(
        "game",
        "function clear_wanted() calls += 1 return could end",
    )
    .unwrap();
    vm.load("client.luau", CLIENT).unwrap();
    assert!(vm.fire_net("wanted:clear", None, &[]).is_empty());
    vm.load("story", "could = false").unwrap();
    assert!(vm.fire_net("wanted:clear", None, &[]).is_empty());
    assert_eq!(
        vm.eval("return {calls, said}").unwrap(),
        json!([2, [["wanted:cleared", true], ["wanted:cleared", false]]])
    );

    let old = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    old.load("fixture", fixture).unwrap();
    old.load("client.luau", CLIENT).unwrap();
    assert!(old.fire_net("wanted:clear", None, &[]).is_empty());
    assert_eq!(
        old.eval("return said").unwrap(),
        json!([["wanted:cleared", false, "old"]])
    );
}

#[test]
fn god_mode_lines_are_yellow() {
    let vm = server();
    switch(&vm, "on");
    god(&vm, 1, "off");
    answer(&vm, 1, false, true);
    clear(&vm);
    assert!(
        vm.fire_net("god:done", Some(1), &[json!(false), json!(true)])
            .is_empty()
    );
    god(&vm, 1, "on");
    clear(&vm);
    assert!(
        vm.fire_net("god:done", Some(1), &[json!(true), json!(true)])
            .is_empty()
    );
    assert_eq!(
        vm.eval(r#"local o = {} for _, s in sent do if s[2] == "chat:add" then table.insert(o, {s[3].text, s[3].color}) end end return o"#)
            .unwrap(),
        json!([["God mode is on: you can't be hurt.", [255, 214, 0]]])
    );
    // Other lines keep the usual colour.
    god(&vm, 2, "on");
    assert_eq!(vm.eval(r#"return sent[1][3].color"#).unwrap(), Json::Null);
}

/// `/kill <args>` from `src`: who was asked to die, then what chat said (text, colour, to).
fn kill(vm: &Vm, src: u32, args: &str) -> (Json, Json) {
    clear(vm);
    let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
    vm.command("kill", src, &args, "kill").unwrap().unwrap();
    killed(vm)
}

fn killed(vm: &Vm) -> (Json, Json) {
    let asked = vm
        .eval(r#"local o = {} for _, s in sent do if s[2] == "kill:do" then table.insert(o, s[1]) end end return o"#)
        .unwrap();
    let lines = vm
        .eval(r#"local o = {} for _, s in sent do if s[2] == "chat:add" then table.insert(o, {s[3].text, s[3].color or false, s[1]}) end end return o"#)
        .unwrap();
    (asked, lines)
}

/// What chat said once the game of `src` answered a kill.
fn kill_done(vm: &Vm, src: u32, args: &[Json]) -> Json {
    clear(vm);
    assert!(vm.fire_net("kill:done", Some(src), args).is_empty());
    killed(vm).1
}

#[test]
fn anyone_kills_themselves_and_only_admins_name_others() {
    let vm = server();
    assert!(
        !vm.command_info("kill").unwrap().restricted,
        "anyone may /kill"
    );
    assert_eq!(kill(&vm, 2, ""), (json!([2]), empty()));
    assert_eq!(
        kill_done(&vm, 2, &[json!(true)]),
        empty(),
        "killing yourself is not announced"
    );
    assert_eq!(
        kill(&vm, 2, "Ann"),
        (
            empty(),
            json!([[
                "Admin access required to kill other players. /kill alone kills you.",
                false,
                2
            ]])
        )
    );
    for selector in ["@a", "@s", "@p", "@r"] {
        assert_eq!(
            kill(&vm, 2, selector).0,
            empty(),
            "{selector} is for admins"
        );
    }
    // Refused in story mode or a race, and an old game says so.
    kill(&vm, 2, "");
    assert_eq!(
        kill_done(&vm, 2, &[json!(false)]),
        json!([[
            "You can't be killed in story mode or during a race.",
            false,
            2
        ]])
    );
    kill(&vm, 2, "");
    assert_eq!(
        kill_done(&vm, 2, &[json!(false), json!("old")]),
        json!([["Your game can't do /kill: update FasterMP.", false, 2]])
    );
    // An answer nobody asked for says nothing.
    assert_eq!(kill_done(&vm, 3, &[json!(true)]), empty());
}

#[test]
fn an_admin_kills_by_name_or_selector_and_chat_says_so_in_yellow() {
    let vm = server();
    let yellow = json!([255, 214, 0]);
    assert_eq!(kill(&vm, 1, "bob").0, json!([2]), "a name, any case");
    assert_eq!(
        kill_done(&vm, 2, &[json!(true)]),
        json!([["An admin has killed Bob with magic.", yellow, -1]]),
        "to everyone"
    );
    assert_eq!(kill(&vm, 1, "#3").0, json!([3]));
    assert_eq!(kill(&vm, 1, "C").0, json!([3]), "the start of a name");
    assert_eq!(kill(&vm, 1, "@s").0, json!([1]));
    assert_eq!(
        kill_done(&vm, 1, &[json!(true)]),
        empty(),
        "the admin themselves: not announced"
    );
    assert_eq!(kill(&vm, 1, "@a").0, json!([1, 2, 3]));
    assert_eq!(
        kill(&vm, 1, "@p").0,
        json!([3]),
        "Cat is 10 m off, Bob 50 m"
    );
    let r = kill(&vm, 1, "@r").0;
    assert!(r.as_array().unwrap().len() == 1, "{r}");
    assert_eq!(
        kill(&vm, 1, "Zed"),
        (empty(), json!([["No player Zed.", false, 1]]))
    );
    assert_eq!(
        kill(&vm, 1, "#9"),
        (empty(), json!([["Nobody is #9.", false, 1]]))
    );
    // The admin hears when it couldn't be done.
    kill(&vm, 1, "Bob");
    assert_eq!(
        kill_done(&vm, 2, &[json!(false)]),
        json!([[
            "Bob can't be killed: they are in story mode or a race.",
            false,
            1
        ]])
    );
    // A late answer is not announced.
    kill(&vm, 1, "Bob");
    vm.load("late", "clock = 6").unwrap();
    assert_eq!(kill_done(&vm, 2, &[json!(true)]), empty());
    // From the console: names and @a, never @s or @p.
    assert_eq!(kill(&vm, 0, "Ann").0, json!([1]));
    assert_eq!(kill(&vm, 0, "@s").0, empty());
    assert_eq!(kill(&vm, 0, "@p").0, empty());
    assert_eq!(kill(&vm, 0, "").0, empty());
}

#[test]
fn the_game_kills_its_own_character_and_an_old_one_says_it_cant() {
    let fixture = r#"
        said, asked, dead = {}, {}, 0
        function net.emit(...) table.insert(said, {...}) end
    "#;
    let vm = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    vm.load("fixture", fixture).unwrap();
    vm.load(
        "game",
        "health = {set = function(n) table.insert(asked, n) return dead end}",
    )
    .unwrap();
    vm.load("client.luau", CLIENT).unwrap();
    assert!(vm.fire_net("kill:do", None, &[]).is_empty());
    vm.load("race", "dead = false").unwrap();
    assert!(vm.fire_net("kill:do", None, &[]).is_empty());
    assert_eq!(
        vm.eval("return {asked, said}").unwrap(),
        json!([[0, 0], [["kill:done", true], ["kill:done", false]]])
    );

    let old = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    old.load("fixture", fixture).unwrap();
    old.load("client.luau", CLIENT).unwrap();
    assert!(old.fire_net("kill:do", None, &[]).is_empty());
    assert_eq!(
        old.eval("return said").unwrap(),
        json!([["kill:done", false, "old"]])
    );
}

/// What `/neverwanted <args>` from `src` sent: who was told what, then the chat lines.
fn never(vm: &Vm, src: u32, args: &str) -> (Json, Json) {
    clear(vm);
    let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
    vm.command("neverwanted", src, &args, "god")
        .unwrap()
        .unwrap();
    told_never(vm)
}

fn told_never(vm: &Vm) -> (Json, Json) {
    let told = vm
        .eval(r#"local o = {} for _, s in sent do if s[2] == "wanted:never" then table.insert(o, {s[1], s[3]}) end end return o"#)
        .unwrap();
    (told, sent(vm).1)
}

/// The chat lines (text and colour) after the game of `src` answers.
fn never_done(vm: &Vm, src: u32, args: &[Json]) -> Json {
    clear(vm);
    assert!(vm.fire_net("wanted:never_done", Some(src), args).is_empty());
    vm.eval(r#"local o = {} for _, s in sent do if s[2] == "chat:add" then table.insert(o, {s[3].text, s[3].color}) end end return o"#)
        .unwrap()
}

#[test]
fn neverwanted_is_for_admins_and_switches_on_and_off() {
    let vm = server();
    let info = vm.command_info("neverwanted").unwrap();
    assert!(info.restricted);
    assert_eq!(info.usage, "/neverwanted [on|off]");
    assert_eq!(
        never(&vm, 2, ""),
        (empty(), json!(["Admin access required."]))
    );
    assert_eq!(
        never(&vm, 0, "on"),
        (empty(), empty()),
        "the console has no character"
    );
    assert_eq!(
        never(&vm, 1, "maybe"),
        (empty(), json!(["Usage: /neverwanted [on|off]"]))
    );
    assert_eq!(
        never(&vm, 1, ""),
        (json!([[1, true]]), empty()),
        "said once the game answers"
    );
    let yellow = json!([255, 214, 0]);
    assert_eq!(
        never_done(&vm, 1, &[json!(true), json!(true)]),
        json!([["Never wanted is on: police leave you alone.", yellow]])
    );
    assert_eq!(
        never(&vm, 1, "").0,
        json!([[1, false]]),
        "no value switches it"
    );
    assert_eq!(
        never_done(&vm, 1, &[json!(false), json!(true)]),
        json!([["Never wanted is off.", yellow]])
    );
    assert_eq!(never(&vm, 1, "ON").0, json!([[1, true]]));
    assert_eq!(
        never(&vm, 1, "on").0,
        json!([[1, true]]),
        "on again stays on"
    );
    assert_eq!(
        never_done(&vm, 1, &[json!(false), json!(true)]),
        empty(),
        "an answer to something not asked is left"
    );
    assert_eq!(
        never_done(&vm, 1, &[json!(true), json!(false)]),
        json!([["Your game can't do never wanted: update FasterMP."]])
    );
    assert_eq!(
        never(&vm, 1, "").0,
        json!([[1, true]]),
        "an old game's never wanted was dropped"
    );
}

#[test]
fn neverwanted_goes_with_admin_and_is_told_again_after_a_restart() {
    let vm = server();
    never(&vm, 1, "on");
    clear(&vm);
    assert!(vm.fire_net("god:hello", Some(1), &[]).is_empty());
    assert_eq!(told_never(&vm).0, json!([[1, true]]));
    clear(&vm);
    assert!(vm.fire("resource_stopping", &[]).is_empty());
    assert_eq!(told_never(&vm).0, json!([[1, false]]));

    never(&vm, 1, "on");
    vm.load("lose", "admin = false").unwrap();
    clear(&vm);
    vm.eval("every_second() return true").unwrap();
    assert_eq!(
        told_never(&vm),
        (
            json!([[1, false]]),
            json!(["Never wanted is off: you are not an admin now."])
        )
    );
    clear(&vm);
    assert!(vm.fire_net("god:hello", Some(1), &[]).is_empty());
    assert_eq!(told_never(&vm).0, empty(), "not an admin: not told");
}

#[test]
fn the_game_holds_never_wanted_when_told_and_an_old_one_says_it_cant() {
    let fixture = r#"
        said, held = {}, nil
        function net.emit(...) table.insert(said, {...}) end
    "#;
    let vm = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    vm.load("fixture", fixture).unwrap();
    vm.load(
        "game",
        "function never_wanted(on) held = on return true end",
    )
    .unwrap();
    vm.load("client.luau", CLIENT).unwrap();
    assert!(vm.fire_net("wanted:never", None, &[json!(true)]).is_empty());
    assert_eq!(vm.eval("return held").unwrap(), json!(true));
    assert!(
        vm.fire_net("wanted:never", None, &[json!(false)])
            .is_empty()
    );
    assert_eq!(
        vm.eval("return {held, said}").unwrap(),
        json!([
            false,
            [
                ["wanted:never_done", true, true],
                ["wanted:never_done", false, true]
            ]
        ])
    );

    let old = Vm::new("god", Limits::CLIENT, |_| {}).unwrap();
    old.load("fixture", fixture).unwrap();
    old.load("client.luau", CLIENT).unwrap();
    assert!(
        old.fire_net("wanted:never", None, &[json!(true)])
            .is_empty()
    );
    assert_eq!(
        old.eval("return said").unwrap(),
        json!([["wanted:never_done", true, false]])
    );
}
