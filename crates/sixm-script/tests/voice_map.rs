use serde_json::{Value as Json, json};
use sixm_script::{Limits, Vm};

const SERVER: &str = include_str!("../../../apps/sixm-server/resources/voice/server.luau");
const CLIENT: &str = include_str!("../../../apps/sixm-server/resources/voice/client.luau");

fn vm(limits: Limits, fixture: &str, script: &str) -> Vm {
    let vm = Vm::new("voice", limits, |_| {}).unwrap();
    vm.load("fixture", fixture).unwrap();
    vm.load("script", script).unwrap();
    vm
}

#[test]
fn the_server_tells_each_player_their_range_without_changing_it() {
    let vm = vm(Limits::SERVER, r#"
        clock, sent, set = 0, {}, {}
        local metres = {[0]=8, [1]=30, [2]=60}
        function now() return clock end
        function notice() end
        voice = {set_mode=function(id, mode) table.insert(set, {id, mode}); return metres[mode] end}
        function net.emit(...) table.insert(sent, {...}) end
    "#, SERVER);
    let ask = |clock: u32, from: u32| {
        vm.load("time", &format!("clock = {clock}")).unwrap();
        let errors = vm.fire_net("voice:ask", Some(from), &[]);
        assert!(errors.is_empty(), "{errors:?}");
    };
    // A new session is in normal: asking keeps it there.
    ask(0, 4);
    assert_eq!(vm.eval("return {set[1], sent[1]}").unwrap(), json!([[4, 1], [4, "voice:range", "normal", 30]]));
    // Choosing shout tells the map at once; asking again keeps shout.
    vm.command("voicerange", 4, &["shout".into()], "voicerange shout").unwrap().unwrap();
    assert_eq!(vm.eval("return sent[2]").unwrap(), json!([4, "voice:range", "shout", 60]));
    ask(5, 4);
    assert_eq!(vm.eval("return {set[#set], sent[3]}").unwrap(), json!([[4, 2], [4, "voice:range", "shout", 60]]));
    // At most once a second.
    ask(5, 4);
    assert_eq!(vm.eval("return #sent").unwrap(), json!(3));
    // Gone, and back in a new session: normal again.
    assert!(vm.fire("player_left", &[json!({"id":4})]).is_empty());
    ask(9, 4);
    assert_eq!(vm.eval("return sent[4]").unwrap(), json!([4, "voice:range", "normal", 30]));
}

#[test]
fn the_map_shows_who_is_near_turned_with_the_player_and_takes_nothing() {
    let vm = vm(Limits::CLIENT, r#"
        clock, messages, asked, pressed, notes = 0, {}, 0, false, {}
        heading = 90
        talking_ids = {[2]=true}
        local people = {
            [1]={id=1, name="Me", pos={x=0, y=0, z=0}},
            [2]={id=2, name="West", pos={x=-10, y=0, z=0}},
            [3]={id=3, name="North", pos={x=0, y=40, z=0}},
            [4]={id=4, name="Far away", pos={x=500, y=0, z=0}},
            [5]={id=5, name="Nowhere"},
        }
        function now() return clock end
        function me() return {id=1, name="Me"} end
        function players() return {people[1], people[2], people[3], people[4], people[5]} end
        function player(id)
            local p = people[id]
            if p and id == 1 then return {id=1, name=p.name, pos=p.pos, heading=heading} end
            return p
        end
        nui_ready = true
        function IsNuiReady() return nui_ready end
        function SendNUIMessage(m) table.insert(messages, m); return true end
        function SetNuiFocus() error("the map takes no focus") end
        input = {action_pressed=function(id) return id == "voicemap" and pressed end}
        input.action_key = function(id) return if id == "voicemap" then "F11" else nil end
        voice = {talking=function(id) return if id == nil then false else talking_ids[id] == true end}
        ui = {notify=function(t) table.insert(notes, t) end}
        function net.emit(name) if name == "voice:ask" then asked += 1 end end
        function last() return messages[#messages] end
    "#, CLIENT);
    let tick = |clock: f64| {
        vm.load("time", &format!("clock = {clock}")).unwrap();
        let errors = vm.fire("tick", &[]);
        assert!(errors.is_empty(), "{errors:?}");
    };
    tick(0.0);
    assert_eq!(vm.eval("return #messages").unwrap(), json!(0), "off until asked");
    // Without the browser UI, F11 says why instead of doing nothing.
    vm.load("no_nui", "nui_ready = false; pressed = true").unwrap();
    tick(0.05);
    assert_eq!(vm.eval("return notes[#notes]").unwrap(), json!("The voice range map needs FasterMP's browser UI (F9: nui status)."));
    vm.load("nui", "nui_ready = true; pressed = false").unwrap();
    tick(0.06);
    // F11.
    vm.load("press", "pressed = true").unwrap();
    tick(0.1);
    vm.load("release", "pressed = false").unwrap();
    assert_eq!(vm.eval("return asked").unwrap(), json!(1), "it asks the server for the range");
    let map = vm.eval("return last().map").unwrap();
    assert_eq!(map["metres"], Json::Null);
    // The server answers: normal, 30 m.
    assert!(vm.fire_net("voice:range", None, &[json!("normal"), json!(30)]).is_empty());
    tick(0.4);
    let map = vm.eval("return last().map").unwrap();
    assert_eq!((map["mode"].clone(), map["metres"].clone(), map["key"].clone()), (json!("normal"), json!(30), json!("F11")));
    let rows = map["rows"].as_array().unwrap();
    // 500 m away and without a position: not on it. Nearest first.
    assert_eq!(rows.iter().map(|r| r["name"].clone()).collect::<Vec<_>>(), [json!("West"), json!("North")]);
    // Facing west (90): the one to the west is straight ahead, north is to the right.
    assert_eq!((rows[0]["x"].clone(), rows[0]["y"].clone(), rows[0]["inside"].clone(), rows[0]["talking"].clone()), (json!(0), json!(10), json!(true), json!(true)));
    assert_eq!((rows[1]["x"].clone(), rows[1]["y"].clone(), rows[1]["inside"].clone()), (json!(40), json!(0), json!(false)));
    // Nothing moved: nothing sent again.
    let count = vm.eval("return #messages").unwrap();
    tick(0.7);
    assert_eq!(vm.eval("return #messages").unwrap(), count);
    // Off with the command.
    vm.command("voicemap", 0, &[], "voicemap").unwrap().unwrap();
    assert_eq!(vm.eval("return last().type").unwrap(), json!("sixm-voicemap-hide"));
    tick(1.0);
    assert_eq!(vm.eval("return last().type").unwrap(), json!("sixm-voicemap-hide"));
    assert_eq!(vm.eval("return notes[#notes]").unwrap(), json!("Voice range map is off."));
}

#[test]
fn someone_straight_above_is_inside_only_within_the_full_distance() {
    let vm = vm(Limits::CLIENT, r#"
        clock, messages, pressed = 0, {}, false
        local people = {
            [1]={id=1, name="Me", pos={x=0, y=0, z=0}},
            [2]={id=2, name="Two floors up", pos={x=0, y=0, z=40}},
            [3]={id=3, name="On the stairs", pos={x=0, y=3, z=4}},
        }
        function now() return clock end
        function me() return {id=1, name="Me"} end
        function players() return {people[1], people[2], people[3]} end
        function player(id)
            local p = people[id]
            if p and id == 1 then return {id=1, name=p.name, pos=p.pos, heading=0} end
            return p
        end
        function IsNuiReady() return true end
        function SendNUIMessage(m) table.insert(messages, m); return true end
        input = {action_pressed=function(id) return id == "voicemap" and pressed end}
        input.action_key = function() return "F11" end
        voice = {talking=function() return false end}
        ui = {notify=function() end}
        function net.emit() end
        function last() return messages[#messages] end
    "#, CLIENT);
    let tick = |clock: f64| {
        vm.load("time", &format!("clock = {clock}")).unwrap();
        let errors = vm.fire("tick", &[]);
        assert!(errors.is_empty(), "{errors:?}");
    };
    vm.load("press", "pressed = true").unwrap();
    tick(0.1);
    vm.load("release", "pressed = false").unwrap();
    assert!(vm.fire_net("voice:range", None, &[json!("normal"), json!(30)]).is_empty());
    tick(0.4);
    let map = vm.eval("return last().map").unwrap();
    let rows = map["rows"].as_array().unwrap();
    // 5 m away counting height: inside. 40 m straight up: drawn on top of
    // you, but out of a 30 m range.
    assert_eq!(rows.iter().map(|r| (r["name"].clone(), r["x"].clone(), r["y"].clone(), r["inside"].clone())).collect::<Vec<_>>(), [
        (json!("On the stairs"), json!(0), json!(3), json!(true)),
        (json!("Two floors up"), json!(0), json!(0), json!(false)),
    ]);
}

#[test]
fn the_map_sends_again_only_what_would_draw_differently() {
    let vm = vm(Limits::CLIENT, r#"
        clock, messages, pressed, placed = 0, {}, false, true
        people = {
            [1]={id=1, name="Me", pos={x=0, y=0, z=0}},
            [2]={id=2, name="Lift", pos={x=0, y=10, z=0}},
        }
        function now() return clock end
        function me() return {id=1, name="Me"} end
        function players() return {people[1], people[2]} end
        function player(id)
            local p = people[id]
            if p and id == 1 then return if placed then {id=1, name=p.name, pos=p.pos, heading=0} else {id=1, name=p.name} end
            return p
        end
        function IsNuiReady() return true end
        function SendNUIMessage(m) table.insert(messages, m); return true end
        input = {action_pressed=function(id) return id == "voicemap" and pressed end}
        input.action_key = function() return "F11" end
        voice = {talking=function() return false end}
        ui = {notify=function() end}
        function net.emit() end
        function last() return messages[#messages] end
    "#, CLIENT);
    let tick = |clock: f64| {
        vm.load("time", &format!("clock = {clock}")).unwrap();
        let errors = vm.fire("tick", &[]);
        assert!(errors.is_empty(), "{errors:?}");
    };
    let count = || vm.eval("return #messages").unwrap();
    vm.load("press", "pressed = true").unwrap();
    tick(0.1);
    vm.load("release", "pressed = false").unwrap();
    assert!(vm.fire_net("voice:range", None, &[json!("normal"), json!(30)]).is_empty());
    tick(0.4);
    assert_eq!(vm.eval("return last().map.rows[1].inside").unwrap(), json!(true));
    // A tenth of a metre: the same picture, nothing sent.
    let before = count();
    vm.load("nudge", "people[2].pos = {x=0.1, y=10.1, z=0}").unwrap();
    tick(0.7);
    assert_eq!(count(), before, "a move under half a metre sends nothing");
    // Straight up, out of range: x and y are the same, but it is sent.
    vm.load("lift", "people[2].pos = {x=0.1, y=10.1, z=40}").unwrap();
    tick(1.0);
    let row = vm.eval("return last().map.rows[1]").unwrap();
    assert_eq!((row["x"].clone(), row["y"].clone(), row["inside"].clone(), row["d"].clone()), (json!(0), json!(10), json!(false), json!(41)));
    // This player is nowhere for a moment (loading): the old picture goes.
    vm.load("gone", "placed = false").unwrap();
    tick(1.3);
    assert_eq!(vm.eval("return last().type").unwrap(), json!("sixm-voicemap-hide"));
    let hidden = count();
    tick(1.6);
    assert_eq!(count(), hidden, "hidden once");
    // Back: drawn again.
    vm.load("back", "placed = true").unwrap();
    tick(1.9);
    assert_eq!(vm.eval("return last().type").unwrap(), json!("sixm-voicemap"));
}

#[test]
fn the_count_inside_is_everyone_not_only_the_rows_that_fit() {
    let vm = vm(Limits::CLIENT, r#"
        clock, messages, pressed = 0, {}, false
        people = {{id=1, name="Me", pos={x=0, y=0, z=0}}}
        -- 30 inside 30 m, 5 past it: more than the 24 rows the map draws.
        for i = 2, 36 do
            table.insert(people, {id=i, name="P" .. i, pos={x=if i <= 31 then i * 0.5 else 40, y=0, z=0}})
        end
        function now() return clock end
        function me() return {id=1, name="Me"} end
        function players() return people end
        function player(id)
            local p = people[id]
            if p and id == 1 then return {id=1, name=p.name, pos=p.pos, heading=0} end
            return p
        end
        function IsNuiReady() return true end
        function SendNUIMessage(m) table.insert(messages, m); return true end
        input = {action_pressed=function(id) return id == "voicemap" and pressed end}
        input.action_key = function() return "F11" end
        voice = {talking=function() return false end}
        ui = {notify=function() end}
        function net.emit() end
        function last() return messages[#messages] end
    "#, CLIENT);
    let tick = |clock: f64| {
        vm.load("time", &format!("clock = {clock}")).unwrap();
        let errors = vm.fire("tick", &[]);
        assert!(errors.is_empty(), "{errors:?}");
    };
    vm.load("press", "pressed = true").unwrap();
    tick(0.1);
    vm.load("release", "pressed = false").unwrap();
    assert!(vm.fire_net("voice:range", None, &[json!("normal"), json!(30)]).is_empty());
    tick(0.4);
    let map = vm.eval("return last().map").unwrap();
    assert_eq!((map["rows"].as_array().unwrap().len(), map["inside"].clone()), (24, json!(30)));
}

#[test]
fn someone_heard_over_a_channel_from_far_away_is_not_on_the_map_or_inside() {
    let vm = vm(Limits::CLIENT, r#"
        clock, messages, pressed = 0, {}, false
        local people = {
            [1]={id=1, name="Me", pos={x=0, y=0, z=0}},
            [2]={id=2, name="Radio far away", pos={x=500, y=0, z=0}},
            [3]={id=3, name="Radio just past range", pos={x=40, y=0, z=0}},
        }
        function now() return clock end
        function me() return {id=1, name="Me"} end
        function players() return {people[1], people[2], people[3]} end
        function player(id)
            local p = people[id]
            if p and id == 1 then return {id=1, name=p.name, pos=p.pos, heading=0} end
            return p
        end
        function IsNuiReady() return true end
        function SendNUIMessage(m) table.insert(messages, m); return true end
        input = {action_pressed=function(id) return id == "voicemap" and pressed end}
        input.action_key = function() return "F11" end
        -- Both are heard, as on a channel, wherever they stand.
        voice = {talking=function(id) return id == 2 or id == 3 end}
        ui = {notify=function() end}
        function net.emit() end
        function last() return messages[#messages] end
    "#, CLIENT);
    let tick = |clock: f64| {
        vm.load("time", &format!("clock = {clock}")).unwrap();
        let errors = vm.fire("tick", &[]);
        assert!(errors.is_empty(), "{errors:?}");
    };
    vm.load("press", "pressed = true").unwrap();
    tick(0.1);
    vm.load("release", "pressed = false").unwrap();
    assert!(vm.fire_net("voice:range", None, &[json!("normal"), json!(30)]).is_empty());
    tick(0.4);
    let map = vm.eval("return last().map").unwrap();
    // The one far away is not drawn; the one just past the range is drawn
    // as talking but outside it. Nobody is counted inside.
    let rows = map["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(|r| (r["name"].clone(), r["inside"].clone(), r["talking"].clone())).collect::<Vec<_>>(), [
        (json!("Radio just past range"), json!(false), json!(true)),
    ]);
    assert_eq!(map["inside"], json!(0));
}

#[test]
fn joining_a_channel_does_not_change_the_range_the_server_tells() {
    let vm = vm(Limits::SERVER, r#"
        clock, sent, joined = 0, {}, {}
        function now() return clock end
        function notice() end
        voice = {
            set_mode=function(id, mode) return 30 end,
            join=function(id, channel) table.insert(joined, {id, channel}); return true end,
            leave=function(id, channel) table.insert(joined, {id, -channel}); return true end,
        }
        function net.emit(...) table.insert(sent, {...}) end
    "#, SERVER);
    // Another resource's `emit` reaches this one's `on`.
    assert!(vm.fire("voice:join", &[json!(4), json!(7)]).is_empty());
    let errors = vm.fire_net("voice:ask", Some(4), &[]);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(vm.fire("voice:leave", &[json!(4), json!(7)]).is_empty());
    assert_eq!(vm.eval("return {joined, sent}").unwrap(), json!([[[4, 7], [4, -7]], [[4, "voice:range", "normal", 30]]]));
}
