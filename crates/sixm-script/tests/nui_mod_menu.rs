use mlua::{LuaSerdeExt, Value};
use serde_json::{Value as Json, json};
use sixm_script::{Limits, Vm};
use std::{cell::RefCell, rc::Rc};

#[test]
fn starter_loads_and_dispatches_in_a_real_resource_vm() {
    let vm = Vm::new("nui_mod_menu", Limits::CLIENT, |_| {}).unwrap();
    let output = Rc::new(RefCell::new(Vec::<Json>::new()));
    let focus = Rc::new(RefCell::new(Vec::<bool>::new()));
    let messages = output.clone();
    vm.enable_nui_callbacks().unwrap();
    vm.function("", "SendNUIMessage", move |lua, v: Value| {
        messages.borrow_mut().push(lua.from_value(v)?);
        Ok(true)
    })
    .unwrap();
    let choices = focus.clone();
    vm.function(
        "",
        "SetNuiFocus",
        move |_, (keys, pointer): (bool, bool)| {
            assert_eq!(keys, pointer);
            choices.borrow_mut().push(keys);
            Ok(true)
        },
    )
    .unwrap();
    vm.function("", "SetNuiFocusKeepInput", |_, keep: bool| {
        assert!(!keep);
        Ok(true)
    })
    .unwrap();
    vm.load(
        "menu.luau",
        include_str!("../../../examples/nui_mod_menu/menu.luau"),
    )
    .unwrap();
    vm.load(
        "client.luau",
        include_str!("../../../examples/nui_mod_menu/client.luau"),
    )
    .unwrap();
    vm.command("modmenu", 0, &[], "modmenu").unwrap().unwrap();
    assert_eq!(*focus.borrow(), [true]);
    assert_eq!(output.borrow()[0]["rows"][0]["value"], true);
    let call = |v: Json| {
        let last = Rc::new(RefCell::new(None));
        let target = last.clone();
        vm.dispatch_nui("mod-menu-action", &v, move |data| {
            *target.borrow_mut() = Some(data.unwrap())
        })
        .unwrap();
        let reply = last.borrow_mut().take().unwrap();
        reply
    };
    assert_eq!(
        call(json!({"action":"select","id":"tips","revision":1,"value":"no"}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"tips","revision":1,"value":false}))["ok"],
        true
    );
    assert_eq!(output.borrow().last().unwrap()["rows"][0]["value"], false);
    assert_eq!(
        call(json!({"action":"select","id":"density","revision":2,"value":"unsupported"}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"density","revision":2,"value":"compact"}))["ok"],
        true
    );
    assert_eq!(
        call(json!({"action":"select","id":"help","revision":3}))["ok"],
        true
    );
    assert_eq!(output.borrow().last().unwrap()["page"], "Help and controls");
    assert_eq!(
        call(json!({"action":"select","id":"tips","revision":3,"value":true}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"key","revision":4}))["ok"],
        true
    );
    assert_eq!(call(json!({"action":"back","revision":5}))["ok"], true);
    assert_eq!(
        output.borrow().last().unwrap()["page"],
        "Player preferences"
    );
    assert_eq!(call(json!({"action":"back","revision":6}))["ok"], true);
    assert_eq!(*focus.borrow(), [true, false]);
    assert_eq!(
        output.borrow().last().unwrap()["action"],
        "sixm-mod-menu:hide"
    );

    vm.command("modmenu", 0, &[], "modmenu").unwrap().unwrap();
    let rev = output.borrow().last().unwrap()["revision"]
        .as_u64()
        .unwrap();
    assert_eq!(
        call(json!({"action":"select","id":"scale","revision":rev,"value":104}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"scale","revision":rev,"value":130}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"controls","revision":rev}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"scale","revision":rev,"value":105}))["ok"],
        true
    );
    assert_eq!(output.borrow().last().unwrap()["rows"][3]["value"], 105);
    assert_eq!(
        call(json!({"action":"select","id":"callsign","revision":rev+1,"value":"two\nlines"}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"callsign","revision":rev+1,"value":"a".repeat(25)}))["ok"],
        false
    );
    assert_eq!(
        call(json!({"action":"select","id":"callsign","revision":rev+1,"value":"Troid"}))["ok"],
        true
    );
    assert_eq!(output.borrow().last().unwrap()["rows"][4]["value"], "Troid");
}

/// A menu open in a real resource VM, from `menu` (a SixMModMenu), with a
/// `t` command that opens it and one, `r`, that redraws it.
fn opened(menu: &str) -> (Vm, Rc<RefCell<Vec<bool>>>) {
    let vm = Vm::new("close_menu", Limits::CLIENT, |_| {}).unwrap();
    let focus = Rc::new(RefCell::new(Vec::<bool>::new()));
    vm.enable_nui_callbacks().unwrap();
    vm.function("", "SendNUIMessage", |_, _: Value| Ok(true))
        .unwrap();
    let choices = focus.clone();
    vm.function("", "SetNuiFocus", move |_, (keys, _): (bool, bool)| {
        choices.borrow_mut().push(keys);
        Ok(true)
    })
    .unwrap();
    vm.function("", "SetNuiFocusKeepInput", |_, _: bool| Ok(true))
        .unwrap();
    vm.load("menu.luau", menu).unwrap();
    vm.load(
        "client.luau",
        r#"local m = SixMModMenu.new({title = "T", pages = {main = {title = "Main", items = {
    {id = "a", kind = "button", label = "A", onSelect = function() return true end}}}}})
register_command("t", m.open, {help = "open"})
register_command("r", m.refresh, {help = "redraw"})"#,
    )
    .unwrap();
    vm.command("t", 0, &[], "t").unwrap().unwrap();
    (vm, focus)
}

fn reply(vm: &Vm, v: Json) -> Json {
    let last = Rc::new(RefCell::new(None));
    let target = last.clone();
    vm.dispatch_nui("mod-menu-action", &v, move |data| {
        *target.borrow_mut() = Some(data.unwrap())
    })
    .unwrap();
    last.borrow_mut().take().unwrap()
}

#[test]
fn the_close_key_closes_a_menu_redrawn_since_the_page_last_heard() {
    for menu in [
        include_str!("../../../examples/nui_mod_menu/menu.luau"),
        include_str!("../../../apps/sixm-server/resources/peds/menu.luau"),
    ] {
        let (vm, focus) = opened(menu);
        // Redrawn (the F3 menu is, when the server answers) after the page
        // sent its close for revision 1.
        vm.command("r", 0, &[], "r").unwrap().unwrap();
        assert_eq!(
            reply(&vm, json!({"action":"select","id":"a","revision":1}))["ok"],
            false,
            "a choice made on what the page showed before is still refused"
        );
        assert_eq!(
            reply(&vm, json!({"action":"close","revision":1}))["ok"],
            true
        );
        assert_eq!(*focus.borrow(), [true, false], "closed, the focus let go");
    }
}
