use sixm_script::{Limits, Vm};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const RESOURCE: &str = include_str!("../../../apps/sixm-server/resources/playerblips/client.luau");

#[test]
fn defaults_on_and_uses_local_commands_without_lying_about_failed_changes() {
    let vm = Vm::new("playerblips", Limits::CLIENT, |_| {}).unwrap();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let next = Rc::new(Cell::new(true));
    let events = Rc::new(RefCell::new(Vec::<String>::new()));
    vm.function("playerblips", "enable", {
        let (calls, next) = (calls.clone(), next.clone());
        move |_, value: bool| {
            calls.borrow_mut().push(value);
            Ok(next.get())
        }
    })
    .unwrap();
    vm.function("ui", "notify", {
        let events = events.clone();
        move |_, (message, _ms): (String, u32)| {
            events.borrow_mut().push(message);
            Ok(())
        }
    })
    .unwrap();
    vm.load("client.luau", RESOURCE).unwrap();
    assert_eq!(*calls.borrow(), [true]);
    assert!(events.borrow().is_empty());
    let run = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        vm.command("blips", 1, &args, "blips").unwrap().unwrap();
    };
    run(&["status"]);
    assert_eq!(events.borrow().last().unwrap(), "Player blips are on.");
    run(&[]);
    assert_eq!(events.borrow().last().unwrap(), "Player blips are off.");
    run(&["bad"]);
    assert!(events.borrow().last().unwrap().contains("/blips on"));
    next.set(false);
    run(&["on"]);
    assert_eq!(
        events.borrow().last().unwrap(),
        "Player blips are unavailable on this client."
    );
    run(&["status"]);
    assert_eq!(events.borrow().last().unwrap(), "Player blips are off.");
    next.set(true);
    run(&["ON"]);
    assert_eq!(events.borrow().last().unwrap(), "Player blips are on.");
    assert_eq!(*calls.borrow(), [true, false, true, true]);
}

#[test]
fn older_clients_are_quiet_until_the_command_is_requested() {
    let vm = Vm::new("playerblips-legacy", Limits::CLIENT, |_| {}).unwrap();
    let events = Rc::new(RefCell::new(Vec::<String>::new()));
    vm.function("ui", "notify", {
        let events = events.clone();
        move |_, (message, _ms): (String, u32)| {
            events.borrow_mut().push(message);
            Ok(())
        }
    })
    .unwrap();
    vm.load("client.luau", RESOURCE).unwrap();
    assert!(events.borrow().is_empty());
    vm.command("blips", 1, &[], "blips").unwrap().unwrap();
    assert!(
        events
            .borrow()
            .last()
            .unwrap()
            .contains("newer FasterMP client")
    );
}
