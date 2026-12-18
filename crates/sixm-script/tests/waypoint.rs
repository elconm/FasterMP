use serde_json::{Value as Json, json};
use sixm_script::{Limits, Vm};

const SERVER: &str = include_str!("../../../apps/sixm-server/resources/waypoint/server.luau");
const CLIENT: &str = include_str!("../../../apps/sixm-server/resources/waypoint/client.luau");

fn vm(limits: Limits, fixture: &str, script: &str) -> Vm {
    let vm = Vm::new("waypoint", limits, |_| {}).unwrap();
    vm.load("fixture", fixture).unwrap();
    vm.load("script", script).unwrap();
    vm
}

#[test]
fn invitations_need_consent_end_and_stay_in_one_zone() {
    let vm = vm(Limits::SERVER, r#"
        clock, sent, people = 0, {}, {}
        for i = 1, 3 do people[i] = {id=i, name="x", pos={}, zone=if i == 3 then 1 else 0} end
        function now() return clock end
        function player(id) return people[id] end
        function players() return people end
        function is_admin(id) return id == 1 end
        function notice() end
        function set_interval(_, f) every_second = f end
        function net.emit(...) table.insert(sent, {...}) end
    "#, SERVER);
    let ask = |clock: u32, from: u32, args: &[Json]| {
        vm.load("time", &format!("clock = {clock}")).unwrap();
        let errors = vm.fire_net("waypoint:ask", Some(from), args);
        assert!(errors.is_empty(), "{errors:?}");
    };
    let sent = || vm.eval("return #sent").unwrap();
    // Player 1 invites everyone: player 3 is in another zone.
    ask(0, 1, &[json!("share"), json!(0), json!(1), json!(1), json!(2), json!(3)]);
    assert_eq!(vm.eval("return {#sent, sent[1][1], sent[1][2]}").unwrap(), json!([1, 2, "waypoint:invite"]));
    // A wrong token, then the right one, then a second time.
    ask(1, 2, &[json!("go"), json!(99), json!(1)]);
    assert_eq!(sent(), json!(1));
    ask(3, 2, &[json!("go"), json!(1), json!(2)]);
    assert_eq!(vm.eval("return {#sent, sent[2][1], sent[2][2]}").unwrap(), json!([2, 2, "waypoint:ok"]));
    ask(5, 2, &[json!("go"), json!(1), json!(3)]);
    // Out of bounds.
    ask(7, 2, &[json!("travel"), json!(0), json!(4), json!(100000), json!(0), json!(1)]);
    assert_eq!(sent(), json!(2));
    // Not accepted for five minutes: it ends.
    ask(40, 1, &[json!("share"), json!(2), json!(5), json!(1), json!(2), json!(3)]);
    vm.load("late", "clock = 341; every_second()").unwrap();
    assert_eq!(vm.eval("return {#sent, sent[4][2]}").unwrap(), json!([4, "waypoint:end"]));
    // Taken back by the sender.
    ask(350, 1, &[json!("share"), json!(0), json!(6), json!(1), json!(2), json!(3)]);
    assert!(vm.fire_net("waypoint:off", Some(1), &[]).is_empty());
    assert_eq!(vm.eval("return {#sent, sent[6][2]}").unwrap(), json!([6, "waypoint:end"]));
}

#[test]
fn nobody_moves_without_asking_and_only_to_the_place_they_saw() {
    let vm = vm(Limits::CLIENT, r#"
        x, moves, page, asked = 5, 0, nil, {}
        function me() return {id=1, name="x"} end
        function roster_session() return {mode="free"} end
        function waypoint() return x, 2, 3 end
        ui = {notify=function() end, page=function(p) page = p end}
        teleport = {busy=function() return false end, to=function(a, _, _, ground) assert(ground); last = a; moves += 1 end}
        function net.emit(...) asked = {...} end
    "#, CLIENT);
    let moves = || vm.eval("return moves").unwrap();
    let tell = |event: &str, args: &[Json]| {
        let errors = vm.fire_net(event, None, args);
        assert!(errors.is_empty(), "{errors:?}");
    };
    assert!(vm.fire("resource_started", &[]).is_empty());
    assert_eq!(vm.eval("return #page.rows").unwrap(), json!(3));
    tell("waypoint:invite", &[json!(1), json!(2), json!("Ann"), json!(1), json!(2), json!(3)]);
    assert_eq!(vm.eval("return page.rows[1].label").unwrap(), json!("Meet #2 Ann"));
    tell("waypoint:ok", &[json!(1), json!(1), json!(1), json!(2), json!(3)]);
    assert_eq!(moves(), json!(0), "an answer to nothing");
    // The marker moves between asking and the answer.
    vm.command("tp", 0, &[], "tp").unwrap().unwrap();
    vm.load("moved", "x = 6").unwrap();
    tell("waypoint:ok", &[json!(1), json!(0), json!(5), json!(2), json!(3)]);
    assert_eq!(moves(), json!(0));
    // Accepted from F3, once.
    assert!(vm.fire("menu_select", &[json!("go")]).is_empty());
    assert_eq!(vm.eval("return asked[2]").unwrap(), json!("go"));
    for _ in 0..2 {
        tell("waypoint:ok", &[json!(2), json!(1), json!(1), json!(2), json!(3)]);
    }
    assert_eq!(moves(), json!(1));
    assert_eq!(vm.eval("return page.rows[1].id").unwrap(), json!("travel"), "the invitation is used");
}

/// The client script with players in: me (#1 Me), Andy #2 near, "Two Words"
/// #3 far, Tide #4; what it said, ran and asked for.
fn tp_client(rights: Option<Json>) -> Vm {
    let vm = vm(
        Limits::CLIENT,
        r#"
        said, ran, went, asked, asked_rights = {}, {}, {}, nil, false
        people = {
            {id=1, name="Me", pos={x=0,y=0,z=0}},
            {id=2, name="Andy", pos={x=10,y=0,z=0}},
            {id=3, name="Two Words", pos={x=500,y=0,z=0}},
            {id=4, name="Tide", pos={x=90,y=0,z=0}},
        }
        function me() return {id=1, name="Me"} end
        function players() return people end
        function player(id) for _, p in people do if p.id == id then return p end end return nil end
        function roster_session() return {mode="free"} end
        function waypoint() return marker end
        function execute(line) table.insert(ran, line) end
        ui = {notify=function(text) table.insert(said, text) end, page=function() end}
        teleport = {busy=function() return false end, player=function(who) table.insert(went, who) end, to=function() end}
        function net.emit(name, ...) if name == "waypoint:rights" then asked_rights = true else asked = {name, ...} end end
    "#,
        CLIENT,
    );
    if let Some(r) = rights {
        assert!(vm.fire_net("waypoint:access", None, &[r]).is_empty());
    }
    vm
}

/// `/tp line`: what it said last, where it went, what it ran.
fn tp(vm: &Vm, line: &str) -> (String, String, String) {
    vm.load("again", "said, ran, went = {}, {}, {}").unwrap();
    let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    vm.command("tp", 0, &args, &format!("tp {line}"))
        .unwrap()
        .unwrap();
    let get = |code: &str| vm.eval(code).unwrap().as_str().unwrap().to_owned();
    (
        get("return said[#said] or ''"),
        get("return table.concat(went, ',')"),
        get("return table.concat(ran, ',')"),
    )
}

#[test]
fn one_tp_goes_to_the_waypoint_a_player_or_moves_others() {
    let vm = tp_client(None);
    // Nothing: the waypoint, once there is one.
    assert_eq!(tp(&vm, "").0, "Place a waypoint on the map, then type /tp.");
    vm.load("marker", "marker = 5").unwrap();
    tp(&vm, "");
    assert_eq!(vm.eval("return asked[2]").unwrap(), json!("travel"));
    // A player: a name start, a number, a name with a space in it.
    assert_eq!(tp(&vm, "An").1, "An");
    assert_eq!(tp(&vm, "#4").1, "#4");
    assert_eq!(tp(&vm, "two words").1, "two words");
    assert_eq!(tp(&vm, "@p").1, "#2", "the nearest other player");
    assert!(["#2", "#3", "#4"].contains(&tp(&vm, "@r").1.as_str()));
    assert_eq!(tp(&vm, "@s").0, "That's you.");
    // Others: only an admin, and the server checks again.
    assert_eq!(
        tp(&vm, "#2 #4"),
        (
            "Only an admin can move other players.".into(),
            "".into(),
            "".into()
        )
    );
    assert!(tp(&vm, "@a").0.contains("admins only"));
    let admin = tp_client(Some(
        json!({"travel": true, "share": true, "player": true, "admin": true}),
    ));
    assert_eq!(tp(&admin, "#2 #4").2, "move #2 #4");
    assert_eq!(tp(&admin, "@a @s").2, "move @a @s");
    assert_eq!(tp(&admin, "@a @s --force").2, "move @a @s --force");
    assert_eq!(
        tp(&admin, "two words").1,
        "two words",
        "still one player, not two"
    );
    // /tpwp is gone, and says what to do.
    vm.command("tpwp", 0, &[], "tpwp").unwrap().unwrap();
    assert_eq!(
        vm.eval("return said[#said]").unwrap(),
        json!("/tpwp is gone: place a waypoint on the map and type /tp.")
    );
    assert_eq!(vm.eval("return #went").unwrap(), json!(0));
}

#[test]
fn the_server_decides_who_may_tp_where() {
    let client = tp_client(Some(
        json!({"travel": false, "share": true, "player": false, "admin": false}),
    ));
    client.load("marker", "marker = 5").unwrap();
    assert_eq!(
        tp(&client, "").0,
        "This server has turned off /tp to your waypoint."
    );
    assert_eq!(client.eval("return asked == nil").unwrap(), json!(true));
    for line in ["Andy", "@p", "@r"] {
        assert_eq!(
            tp(&client, line),
            (
                "This server has turned off /tp to players.".into(),
                "".into(),
                "".into()
            ),
            "{line}"
        );
    }
    // What the server sends each player: "admin" depends on who they are.
    let server = vm(
        Limits::SERVER,
        r#"
        sent = {}
        people = {{id=1, name="a", zone=0}, {id=2, name="b", zone=0}}
        function players() return people end
        function player(id) return people[id] end
        function is_admin(id) return id == 1 end
        function now() return 0 end
        function notice() end
        function set_interval(_, f) tick = f end
        function net.emit(id, name, r) if name == "waypoint:access" then sent[id] = r end end
    "#,
        &SERVER.replace(r#"player="all""#, r#"player="admin""#),
    );
    assert!(server.fire("resource_started", &[]).is_empty());
    assert_eq!(
        server.eval("return sent[1]").unwrap(),
        json!({"travel": true, "share": true, "player": true, "admin": true, "coords": true})
    );
    assert_eq!(
        server.eval("return sent[2]").unwrap(),
        json!({"travel": true, "share": true, "player": false, "admin": false, "coords": false})
    );
    // Made an admin while in: told within a second, without a rejoin.
    server
        .load(
            "promoted",
            "sent = {}; function is_admin(id) return true end; tick()",
        )
        .unwrap();
    assert_eq!(
        server.eval("return sent[2]").unwrap(),
        json!({"travel": true, "share": true, "player": true, "admin": true, "coords": true})
    );
    assert_eq!(
        server.eval("return sent[1] == nil").unwrap(),
        json!(true),
        "only who changed"
    );
}

#[test]
fn departure_never_turns_a_visit_into_a_move() {
    for admin in [false, true] {
        let vm = tp_client(Some(json!({"admin":admin, "player":true})));
        vm.load("rename", r#"people[3].name = "Andy Tide""#).unwrap();
        assert_eq!(tp(&vm, "Andy Tide").1, "Andy Tide");
        vm.load("leave", "table.remove(people, 3)").unwrap();
        for line in ["Andy Tide", "player #4", "#3", "Andy @s"] {
            let (_, visit, moved) = tp(&vm, line);
            assert_eq!(visit, line);
            assert!(moved.is_empty());
        }
        assert!(tp(&vm, "@s #2").2.is_empty());
    }
}

#[test]
fn legacy_tpwp_still_requests_travel() {
    let vm = tp_client(None);
    vm.load("legacy", "teleport.player = nil; marker = 5").unwrap();
    vm.command("tpwp", 0, &[], "tpwp").unwrap().unwrap();
    assert_eq!(vm.eval("return asked[2]").unwrap(), json!("travel"));
}

/// The server tells a game its rights once, when it joins. A game whose
/// waypoint script wasn't running yet (a resource it had to download first)
/// missed that and stayed "not an admin", so /tp #a #b refused. The script now
/// asks as soon as it runs, and the server answers each player at most once a
/// second.
#[test]
fn a_game_that_missed_its_rights_can_ask_for_them() {
    let client = tp_client(None);
    assert_eq!(client.eval("return asked_rights").unwrap(), json!(true));
    let server = vm(
        Limits::SERVER,
        r#"
        sent, clock = {}, 0
        people = {{id=1, name="a", zone=0}, {id=2, name="b", zone=0}}
        function players() return people end
        function player(id) return people[id] end
        function is_admin(id) return id == 1 end
        function now() return clock end
        function notice() end
        function set_interval(_, f) tick = f end
        function net.emit(id, name, r) if name == "waypoint:access" then sent[id] = (sent[id] or 0) + 1; last = r end end
    "#,
        SERVER,
    );
    let ask = |from: u32| assert!(server.fire_net("waypoint:rights", Some(from), &[]).is_empty());
    let told = |id: u32| server.eval(&format!("return sent[{id}] or 0")).unwrap();
    ask(1);
    assert_eq!(told(1), json!(1));
    assert_eq!(server.eval("return last.admin").unwrap(), json!(true));
    ask(2);
    assert_eq!(server.eval("return last.admin").unwrap(), json!(false));
    // Asking again at once is not answered; a second later it is.
    ask(1);
    assert_eq!(told(1), json!(1));
    server.load("later", "clock = 1").unwrap();
    ask(1);
    assert_eq!(told(1), json!(2));
    // Nobody can ask for another's rights, or without being there.
    ask(9);
    assert_eq!(told(9), json!(0));
}

/// What `/tp line` asked the server for: the action and the place, or nil.
fn asked_place(vm: &Vm, line: &str) -> (String, Json) {
    vm.load("clear", "asked = nil").unwrap();
    let said = tp(vm, line).0;
    let place = vm
        .eval("return if asked then {asked[2], asked[5], asked[6], asked[7]} else nil")
        .unwrap();
    (said, place)
}

#[test]
fn tp_goes_to_coordinates_and_tilde_is_where_you_are() {
    let vm = tp_client(Some(json!({"admin": true, "player": true, "coords": true})));
    vm.load("here", "people[1].pos = {x=10, y=20, z=30}")
        .unwrap();
    let place = |line: &str| asked_place(&vm, line).1;
    assert_eq!(place("~ ~ ~100"), json!(["coords", 10, 20, 130]), "Z is up");
    assert_eq!(place("1000 100 30"), json!(["coords", 1000, 100, 30]));
    assert_eq!(place("~5 ~-5 ~"), json!(["coords", 15, 15, 30]));
    assert_eq!(place("-52.5 +7 .5"), json!(["coords", -52.5, 7, 0.5]));
    // Not three good values: it says how, and asks for nothing.
    for line in ["~ ~", "10 20", "1 2 ~x", "~ ~ ~ ~", "~"] {
        let (said, place) = asked_place(&vm, line);
        assert!(
            said.starts_with("Coordinates need three values"),
            "{line}: {said}"
        );
        assert_eq!(place, Json::Null, "{line}");
    }
    let (said, place) = asked_place(&vm, "1000000 0 0");
    assert!(said.contains("under 100000"), "{said}");
    assert_eq!(place, Json::Null);
    let (said, place) = asked_place(&vm, "~ ~ ~99990");
    assert!(said.contains("under 100000"), "{said}");
    assert_eq!(place, Json::Null);
    // Where I am isn't known yet: only ~ needs it.
    vm.load("lost", "people[1].pos = nil").unwrap();
    let (said, place) = asked_place(&vm, "~ ~ ~1");
    assert!(said.contains("position isn't known"), "{said}");
    assert_eq!(place, Json::Null);
    assert_eq!(place_of(&vm, "1 2 3"), json!(["coords", 1, 2, 3]));
    // Other three-word forms are still what they were.
    assert_eq!(tp(&vm, "@a @s --force").2, "move @a @s --force");
    assert_eq!(tp(&vm, "Two Words x").1, "Two Words x");
}

fn place_of(vm: &Vm, line: &str) -> Json {
    asked_place(vm, line).1
}

#[test]
fn coordinates_need_the_right_and_keep_their_height() {
    // Not allowed: said why, nothing asked.
    for (rights, why) in [
        (
            json!({"admin": false, "player": true}),
            "Only an admin can teleport to coordinates.",
        ),
        (
            json!({"admin": true, "player": true, "coords": false}),
            "This server has turned off /tp to coordinates.",
        ),
    ] {
        let vm = tp_client(Some(rights));
        assert_eq!(asked_place(&vm, "1 2 3"), (why.to_owned(), Json::Null));
    }
    // An old server says nothing of coords: not allowed.
    let vm = tp_client(None);
    assert_eq!(asked_place(&vm, "1 2 3").1, Json::Null);
    // Allowed: the answer moves me straight to the exact height, with no
    // marker and no trip, even while the game reports one under way (it
    // refuses that itself).
    let vm = tp_client(Some(json!({"admin": true, "player": true, "coords": true})));
    vm.load(
        "to",
        "function teleport.to(x, y, z, ground, opts) went_to = {x, y, z, ground, opts.exact, opts.direct} end
         function teleport.busy() return true end",
    )
    .unwrap();
    assert_eq!(place_of(&vm, "1 2 300"), json!(["coords", 1, 2, 300]));
    let seq = vm.eval("return asked[4]").unwrap();
    assert!(
        vm.fire_net(
            "waypoint:ok",
            None,
            &[seq, json!(0), json!(1), json!(2), json!(300)]
        )
        .is_empty()
    );
    assert_eq!(
        vm.eval("return went_to").unwrap(),
        json!([1, 2, 300, false, true, true])
    );
    // A place the server didn't echo back is not used.
    vm.load("reset", "went_to = nil").unwrap();
    place_of(&vm, "5 6 7");
    let seq = vm.eval("return asked[4]").unwrap();
    assert!(
        vm.fire_net(
            "waypoint:ok",
            None,
            &[seq, json!(0), json!(5), json!(6), json!(8)]
        )
        .is_empty()
    );
    assert_eq!(vm.eval("return went_to").unwrap(), Json::Null);
}

#[test]
fn the_server_lets_only_admins_use_coordinates_by_default() {
    let server = |script: &str| {
        vm(
            Limits::SERVER,
            r#"
            sent, clock = {}, 0
            people = {{id=1, name="a", zone=0, pos={}}, {id=2, name="b", zone=0, pos={}}}
            function players() return people end
            function player(id) return people[id] end
            function is_admin(id) return id == 1 end
            function now() clock += 2; return clock end
            function notice(id, text) said = text end
            function set_interval() end
            function net.emit(id, name, ...) if name == "waypoint:ok" then table.insert(sent, {id, ...}) end end
        "#,
            script,
        )
    };
    let ask = |vm: &Vm, from: u32, x: f64| {
        let args = [
            json!("coords"),
            json!(0),
            json!(1),
            json!(x),
            json!(2),
            json!(3),
        ];
        assert!(vm.fire_net("waypoint:ask", Some(from), &args).is_empty());
        vm.eval("return #sent").unwrap()
    };
    let admin_only = server(SERVER);
    assert_eq!(ask(&admin_only, 2, 1.0), json!(0), "not an admin");
    assert_eq!(
        admin_only.eval("return said").unwrap(),
        json!("This server doesn't allow that for you.")
    );
    assert_eq!(ask(&admin_only, 1, 1.0), json!(1));
    assert_eq!(
        admin_only.eval("return sent[1]").unwrap(),
        json!([1, 1, 0, 1, 2, 3])
    );
    assert_eq!(ask(&admin_only, 1, 100000.0), json!(1), "off the map");
    let everyone = server(&SERVER.replace(r#"coords="admin""#, r#"coords="all""#));
    assert_eq!(ask(&everyone, 2, 1.0), json!(1));
    let off = server(&SERVER.replace(r#"coords="admin""#, r#"coords="off""#));
    assert_eq!(ask(&off, 1, 1.0), json!(0), "off for admins too");
}
