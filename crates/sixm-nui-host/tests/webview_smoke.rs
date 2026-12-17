//! Tests the real embedded browser and its local resource bridge, without starting LARP.
#![cfg(windows)]

#[path = "../src/wire.rs"]
mod wire;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

struct Fixture(HWND);
impl Fixture {
    fn new() -> Self {
        let class: Vec<_> = "sgaWindowClass".encode_utf16().chain([0]).collect();
        // Only this test process registers the synthetic class. It is never shown.
        unsafe {
            let module = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: module,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            // Once for the process: each test has its own window of it.
            static CLASS: std::sync::Once = std::sync::Once::new();
            CLASS.call_once(|| assert_ne!(RegisterClassW(&wc), 0));
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            assert!(!hwnd.is_null());
            Self(hwnd)
        }
    }

    fn pump(&self) {
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..160 {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

struct Helper(Child);
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "requires the Windows Edge WebView2 runtime and a desktop session"]
fn real_browser_delivers_assets_messages_and_callbacks() {
    use windows_sys::Win32::UI::HiDpi::{
        AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_UNAWARE,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
        GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext,
    };
    // Keep the reference GetClientRect in fixture units too. The test
    // already checks the rendered console's width and quarter-height.
    struct Restore(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT);
    impl Drop for Restore {
        fn drop(&mut self) {
            unsafe { SetThreadDpiAwarenessContext(self.0); }
        }
    }
    let awareness = match std::env::var("SIXM_FIXTURE_DPI").as_deref() {
        Ok("pmv2") => DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        Ok("system") => DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
        _ => DPI_AWARENESS_CONTEXT_UNAWARE,
    };
    let previous = unsafe { SetThreadDpiAwarenessContext(awareness) };
    assert!(!previous.is_null());
    let _restore = Restore(previous);
    let fixture = Fixture::new();
    assert_ne!(unsafe {
        AreDpiAwarenessContextsEqual(
            GetWindowDpiAwarenessContext(fixture.0),
            awareness,
        )
    }, 0);
    let mut helper = Helper(
        Command::new(env!("CARGO_BIN_EXE_sixm-nui-host"))
            .args(["--game-pid", &std::process::id().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()
            .unwrap(),
    );
    let mut input = helper.0.stdin.take().unwrap();
    let mut output = helper.0.stdout.take().unwrap();
    let (events, rx) = mpsc::channel::<Value>();
    let _reader = thread::spawn(move || {
        while let Ok(v) = wire::read_frame(&mut output, wire::MAX_EVENT) {
            if events.send(v).is_err() {
                break;
            }
        }
    });

    let html = r#"<!doctype html><meta charset="utf-8"><script defer src="main.js"></script>"#;
    let js = r#"
const options = (body) => ({method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
window.addEventListener('message', async ({data}) => {
    const edge = document.createElement('button');
    edge.style.cssText='position:fixed;right:0;bottom:0;width:24px;height:24px';
    document.body.appendChild(edge);
    const x=(data.width-8)/devicePixelRatio, y=(data.height-8)/devicePixelRatio;
    const hit=document.elementFromPoint(x,y)===edge;
    const res = await fetch('/echo', options({payload:data.payload,hit}));
    const reply = await res.json();
    await fetch('https://' + GetParentResourceName() + '/roundtrip', options(reply));
});
"#;
    wire::write_frame(
        &mut input,
        &json!({
            "op":"mount","hidden":true,"name":"nui_demo","gen":42,"entry":"ui/index.html",
            "files":{"ui/index.html":STANDARD.encode(html),"ui/main.js":STANDARD.encode(js)},
        }),
        wire::MAX_FRAME,
    )
    .unwrap();

    let end = Instant::now() + Duration::from_secs(35);
    let mut ready = false;
    let mut echo = false;
    let mut chat_live = false;
    let mut console_live = false;
    while Instant::now() < end {
        fixture.pump();
        while let Ok(event) = rx.try_recv() {
            assert_ne!(
                event["op"], "error",
                "WebView initialization failed: {event}"
            );
            if event["op"] == "stage" {
                // The shared view that holds resource pages reports itself first.
                assert_eq!(event["ok"], true, "stage failed: {event}");
                continue;
            }
            if console_live && event["name"] == "sixm-system-console" {
                match (event["op"].as_str(), event["route"].as_str()) {
                    (Some("ready"), _) => {
                        for op in [
                            json!({"op":"suspend","value":true}),
                            json!({"op":"visibility","name":"sixm-system-console","value":true}),
                            json!({"op":"msg","name":"sixm-system-console","data":{"type":"sixm-console-frame",
                                "rows":[[{"text":"<b>literal console line</b>","tone":"warn"}]],"input":"help","scroll":0,"closeKey":"F8"}}),
                        ] {
                            wire::write_frame(&mut input, &op, wire::MAX_FRAME).unwrap();
                        }
                    }
                    (Some("call"), Some("fixture-seen")) => {
                        let mut client = RECT::default();
                        assert_ne!(unsafe { GetClientRect(fixture.0, &mut client) }, 0);
                        let expected_h = (client.bottom - client.top) / 4;
                        let expected_w = client.right - client.left;
                        assert_eq!(event["data"]["text"], "<b>literal console line</b>");
                        assert_eq!(event["data"]["draft"], "help");
                        assert!(
                            (event["data"]["height"].as_f64().unwrap() - f64::from(expected_h))
                                .abs()
                                <= 3.0
                        );
                        assert!(
                            (event["data"]["width"].as_f64().unwrap() - f64::from(expected_w))
                                .abs()
                                <= 3.0
                        );
                        return;
                    }
                    _ => panic!("unexpected console IPC event: {event}"),
                }
                continue;
            }
            if chat_live && event["name"] == "chat" {
                match (event["op"].as_str(), event["route"].as_str()) {
                    (Some("ready"), _) => {
                        for data in [
                            json!({"type":"sixm-server-chat","open":true,"initial":"typed draft",
                                "lines":[],"history":[],"commands":[]}),
                                                        json!({"type":"chat-test-pad","action":"accept"}),
                            json!({"type":"chat-test-pad","action":"back"}),
                            json!({"type":"chat-test-key","key":"Enter"}),
                        ] {
                            wire::write_frame(
                                &mut input,
                                &json!({"op":"msg","name":"chat","data":data}),
                                wire::MAX_FRAME,
                            )
                            .unwrap();
                        }
                    }
                    (Some("call"), Some("server-chat")) => {
                        assert_eq!(event["data"]["action"], "send");
                        assert_eq!(event["data"]["text"], "typed draft");
                        console_live = true;
                        let html = include_str!("../../../mods/sixm/src/console_ui/index.html");
                        let css = include_str!("../../../mods/sixm/src/console_ui/console.css");
                        let script = concat!(
                            include_str!("../../../mods/sixm/src/console_ui/console.js"),
                            r#"
window.addEventListener('message',({data})=>{
    if(data?.type!=='sixm-console-frame')return;
    setTimeout(()=>fetch('/fixture-seen',{method:'POST',headers:{'Content-Type':'application/json'},
      body:JSON.stringify({width:innerWidth*devicePixelRatio,height:innerHeight*devicePixelRatio,
        text:document.querySelector('.row')?.textContent,draft:document.getElementById('typed')?.textContent})}),250);
});
"#
                        );
                        wire::write_frame(&mut input,&json!({
                            "op":"mount","name":"sixm-system-console","gen":44,"entry":"index.html","hidden":true,
                            "files":{"index.html":STANDARD.encode(html),"console.css":STANDARD.encode(css),"console.js":STANDARD.encode(script)}
                        }),wire::MAX_FRAME).unwrap();
                    }
                    _ => panic!("unexpected chat IPC event: {event}"),
                }
                continue;
            }
            assert_eq!(event["name"], "nui_demo");
            assert_eq!(event["gen"], 42);
            match (event["op"].as_str(), event["route"].as_str()) {
                (Some("ready"), _) => {
                    ready = true;
                    let mut client = RECT::default();
                    unsafe {
                        assert_ne!(GetClientRect(fixture.0, &mut client), 0);
                        let class: Vec<_> = "SixM.NUI.Pane".encode_utf16().chain([0]).collect();
                        let pane = FindWindowExW(fixture.0, null_mut(), class.as_ptr(), null());
                        assert!(!pane.is_null());
                        assert_ne!(AreDpiAwarenessContextsEqual(
                            GetWindowDpiAwarenessContext(pane), awareness
                        ), 0);
                        let mut bounds = RECT::default();
                        assert_ne!(GetClientRect(pane, &mut bounds), 0);
                        assert_eq!((bounds.right, bounds.bottom), (client.right, client.bottom));
                        assert_ne!(SetWindowPos(fixture.0, null_mut(), -48, 20, 0, 0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER), 0);
                    }
                    wire::write_frame(
                        &mut input,
                        &json!({
                            "op":"msg", "name":"nui_demo", "data":{
                                "payload":"hello from FasterMP","width":client.right,"height":client.bottom
                            }
                        }),
                        wire::MAX_FRAME,
                    )
                    .unwrap();
                }
                (Some("call"), Some("echo")) => {
                    assert_eq!(event["data"]["payload"], "hello from FasterMP");
                    assert_eq!(event["data"]["hit"], true);
                    echo = true;
                    wire::write_frame(&mut input, &json!({
                        "op":"reply", "name":"nui_demo", "gen":42, "id":event["id"], "data":{"ok":true}
                    }), wire::MAX_FRAME).unwrap();
                }
                (Some("call"), Some("roundtrip")) => {
                    assert!(ready && echo, "must finish handshake before echo");
                    assert_eq!(event["data"]["ok"], true);
                    chat_live = true;
                    let html =
                        include_str!("../../../apps/sixm-server/resources/chat/ui/index.html");
                    let script = concat!(
                        include_str!("../../../apps/sixm-server/resources/chat/ui/chat.js"),
                        r#"
window.addEventListener('message', ({data}) => {
    if(data?.type==='chat-test-pad'){
        window.dispatchEvent(new MessageEvent('message',{data:{type:'sixm-controller',action:data.action}}));
        const keyboard=!!document.querySelector('[role=dialog]');
        if(keyboard!==(data.action==='accept'))throw new Error('controller A/B did not toggle the keyboard');
        window._padKeyboard=keyboard;
    }
    if(data?.type === 'chat-test-key'&&window._padKeyboard===false){
        const input=document.getElementById('line'), saved=input.value;
        const status=document.getElementById('chat-status');
        if(input.maxLength>=0)throw new Error('chat must not truncate UTF-16 units');
        input.value='a'.repeat(199)+String.fromCodePoint(0x1f642);
        input.dispatchEvent(new InputEvent('input',{inputType:'insertFromPaste'}));
        if(status.textContent)throw new Error('200 code points rejected');
        input.dispatchEvent(new CompositionEvent('compositionstart'));
        input.value+='b';
        input.dispatchEvent(new InputEvent('input',{isComposing:true}));
        if(status.textContent)throw new Error('composition interrupted');
        input.dispatchEvent(new CompositionEvent('compositionend'));
        if(!status.textContent)throw new Error('201 code points accepted');
        document.getElementById('send').click();
        input.value=saved;
        input.dispatchEvent(new Event('input'));
        if(status.textContent)throw new Error('valid draft still blocked');
        setTimeout(()=>input.dispatchEvent(new KeyboardEvent('keydown',{
            key:'Enter',bubbles:true,cancelable:true
        })),200);
    }
});
"#
                    );
                    let css = include_str!("../../../apps/sixm-server/resources/chat/ui/chat.css");
                    let theme =
                        include_str!("../../../apps/sixm-server/resources/chat/ui/menu.css");
                    wire::write_frame(&mut input, &json!({
                        "op":"mount","hidden":true,"name":"chat","gen":43,"entry":"ui/index.html",
                        "files":{"ui/index.html":STANDARD.encode(html),"ui/chat.js":STANDARD.encode(script),
                            "ui/chat.css":STANDARD.encode(css),"ui/menu.css":STANDARD.encode(theme)},
                    }), wire::MAX_FRAME).unwrap();
                }
                _ => panic!("unexpected IPC event: {event}"),
            }
        }
        if let Some(status) = helper.0.try_wait().unwrap() {
            panic!("Browser helper exited before the round trip: {status}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!(
        "Browser round trip timed out (ready={ready}, echo={echo}, chat_live={chat_live}, console_live={console_live})"
    );
}

/// A page has its own files and callbacks, and no network.
#[test]
#[ignore = "requires the Windows Edge WebView2 runtime and a desktop session"]
fn a_page_has_its_own_files_and_no_network() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let fixture = Fixture::new();
    let mut helper = Helper(
        Command::new(env!("CARGO_BIN_EXE_sixm-nui-host"))
            .args(["--game-pid", &std::process::id().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()
            .unwrap(),
    );
    let mut input = helper.0.stdin.take().unwrap();
    let mut output = helper.0.stdout.take().unwrap();
    let (events, rx) = mpsc::channel::<Value>();
    let _reader = thread::spawn(move || {
        while let Ok(v) = wire::read_frame(&mut output, wire::MAX_EVENT) {
            if events.send(v).is_err() {
                break;
            }
        }
    });
    let html = r#"<!doctype html><meta charset="utf-8"><script defer src="main.js"></script>"#;
    let js = r#"
const at='127.0.0.1:PORT', tries={
    preconnect(){for(const rel of ['preconnect','dns-prefetch','prefetch','preload','prerender'])for(const p of ['https://','http://']){
        const l=document.createElement('link');l.rel=rel;l.href=p+at+'/';if(rel==='preload')l.as='image';document.head.appendChild(l);}},
    fetch(){fetch('http://'+at+'/').catch(()=>{});},
    image(){new Image().src='https://'+at+'/x.png';},
    beacon(){navigator.sendBeacon('https://'+at+'/','x');},
    socket(){new WebSocket('ws://'+at+'/');},
    frame(){const f=document.createElement('iframe');f.src='https://'+at+'/';document.body.appendChild(f);},
    webrtc(){const c=new RTCPeerConnection({iceTransportPolicy:'relay',iceServers:[{urls:'turn:'+at+'?transport=tcp',username:'a',credential:'b'}]});
        c.createDataChannel('x');c.createOffer().then(o=>c.setLocalDescription(o));},
};
addEventListener('load',()=>{
    const failed=[];
    const own=Promise.all([fetch('data.json').then(r=>r.json()).then(v=>v.n===5),
        fetch('/ui/data.json').then(r=>r.json()).then(v=>v.n===5),
        new Promise(ok=>{const i=new Image();i.onload=()=>ok(true);i.onerror=()=>ok(false);i.src='own.svg';})]);
    for(const [name,f] of Object.entries(tries))try{f()}catch(e){failed.push(name)}
    own.catch(e=>[String(e)]).then(own=>fetch('/tried',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({failed,own})}));
    setTimeout(()=>{location.href='https://'+at+'/';open('https://'+at+'/');},1500);
});
"#
    .replace("PORT", &port.to_string());
    wire::write_frame(
        &mut input,
        &json!({
            "op":"mount","hidden":true,"name":"nui_demo","gen":7,"entry":"ui/index.html",
            "files":{"ui/index.html":STANDARD.encode(html),"ui/main.js":STANDARD.encode(js),"ui/data.json":STANDARD.encode("{\"n\":5}"),
                "ui/own.svg":STANDARD.encode("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"/>")},
        }),
        wire::MAX_FRAME,
    )
    .unwrap();
    let start = Instant::now();
    let mut tried = None;
    // Its own files and callbacks work; then time for what is only started.
    while tried.is_none_or(|t: Instant| t.elapsed() < Duration::from_secs(8)) {
        assert!(start.elapsed() < Duration::from_secs(45), "the page never ran");
        fixture.pump();
        while let Ok(event) = rx.try_recv() {
            assert_ne!(event["op"], "error", "{event}");
            if event["route"] == "tried" {
                assert_eq!(event["data"]["own"], json!([true, true, true]), "its own files");
                println!("not possible in the page: {}", event["data"]["failed"]);
                tried = Some(Instant::now());
            }
        }
        match listener.accept() {
            Ok((mut to, _)) => {
                use std::io::Read;
                to.set_nonblocking(false).unwrap();
                to.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
                let mut first = [0; 64];
                let n = to.read(&mut first).unwrap_or(0);
                panic!("the page got through: {:?}", String::from_utf8_lossy(&first[..n]));
            }
            Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock),
        }
        assert!(helper.0.try_wait().unwrap().is_none(), "the helper ended");
        thread::sleep(Duration::from_millis(10));
    }
}
