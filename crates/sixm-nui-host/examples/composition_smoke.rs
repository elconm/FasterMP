//! Isolated, noninteractive proof of same-window composition and routed click.
#[cfg(windows)]
#[path = "../src/composition.rs"]
mod composition;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/scale.rs"]
mod scale;
#[cfg(windows)]
#[path = "../../../mods/sixm/src/directory/assets.rs"]
mod menu_assets;
#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{
        ptr::{null, null_mut},
        sync::mpsc,
        time::{Duration, Instant},
    };
    use webview2_com::{
        AddScriptToExecuteOnDocumentCreatedCompletedHandler,
        CreateCoreWebView2CompositionControllerCompletedHandler as CC,
        CreateCoreWebView2EnvironmentCompletedHandler as EC, Microsoft::Web::WebView2::Win32::*,
        WebMessageReceivedEventHandler, WebResourceRequestedEventHandler, take_pwstr,
    };
    use windows::{
        Win32::{
            Foundation::{E_POINTER, HWND, POINT},
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::Shell::SHCreateMemStream,
        },
        core::{Interface, PCWSTR, w},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        use windows_sys::Win32::UI::HiDpi::*;
        let awareness = match std::env::var("SIXM_FIXTURE_DPI").as_deref() {
            Ok("pmv2") => DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            Ok("system") => DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
            _ => DPI_AWARENESS_CONTEXT_UNAWARE,
        };
        assert!(!SetThreadDpiAwarenessContext(awareness).is_null());
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC").as_ptr(),
            w!("FasterMP composition smoke").as_ptr(),
            WS_POPUP,
            0,
            0,
            1024,
            720,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        // Start opposite the fixture. Without the binding this assertion fails
        // even when the desktop and the unaware window both use 96 DPI.
        let opposite = if awareness == DPI_AWARENESS_CONTEXT_UNAWARE {
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        } else {
            DPI_AWARENESS_CONTEXT_UNAWARE
        };
        assert!(!SetThreadDpiAwarenessContext(opposite).is_null());
        scale::bind_surface_thread(hwnd)?;
        assert_ne!(AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), awareness), 0);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let path = tempfile::tempdir()?;
        let profile: Vec<u16> = path
            .path()
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let (tx, rx) = mpsc::channel();
        EC::wait_for_async_operation(
            Box::new(move |cb| {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    PCWSTR(profile.as_ptr()),
                    None,
                    &cb,
                )
                .map_err(Into::into)
            }),
            Box::new(move |status, env| {
                status?;
                let _ = tx.send(env.ok_or_else(|| windows::core::Error::from(E_POINTER))?);
                Ok(())
            }),
        )
        .map_err(|e| format!("{e:?}"))?;
        let env = rx.recv()?.cast::<ICoreWebView2Environment3>()?;
        let native = HWND(hwnd);
        let (tx, rx) = mpsc::channel();
        CC::wait_for_async_operation(
            Box::new(move |cb| {
                env.CreateCoreWebView2CompositionController(native, &cb)
                    .map_err(Into::into)
            }),
            Box::new(move |status, controller| {
                status?;
                let _ = tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER))?);
                Ok(())
            }),
        )
        .map_err(|e| format!("{e:?}"))?;
        let surface = composition::Surface::attach(native, rx.recv()?)?;
        let size = scale::surface_size(hwnd).ok_or("No client area")?;
        assert_eq!(size, (1024, 720));
        surface.size(size.0, size.1)?;
        let mut position = scale::ParentPosition::default();
        assert!(position.update(hwnd, &surface.controller));
        let core = surface.controller.CoreWebView2()?;
        let (tx, rx) = mpsc::channel();
        let mut token = Default::default();
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut value = windows::core::PWSTR::null();
                    args.TryGetWebMessageAsString(&mut value)?;
                    let _ = tx.send(webview2_com::take_pwstr(value));
                }
                Ok(())
            })),
            &mut token,
        )?;
        const ROOT: &str = "https://sixm.test.invalid/";
        let resource_env = core.cast::<ICoreWebView2_2>()?.Environment()?;
        core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        let mut resources_token = Default::default();
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = windows::core::PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    let file = url.strip_prefix(ROOT).and_then(menu_assets::file);
                    let response = if let Some((bytes, headers)) = file {
                        let stream = SHCreateMemStream(Some(bytes))
                            .ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                        let h: Vec<u16> = format!("Content-Type: {headers}")
                            .encode_utf16()
                            .chain(Some(0))
                            .collect();
                        resource_env.CreateWebResourceResponse(
                            &stream,
                            200,
                            w!("OK"),
                            PCWSTR(h.as_ptr()),
                        )?
                    } else {
                        resource_env.CreateWebResourceResponse(
                            None,
                            404,
                            w!("Not Found"),
                            PCWSTR::null(),
                        )?
                    };
                    args.SetResponse(&response)?;
                }
                Ok(())
            })),
            &mut resources_token,
        )?;
        let script = include_str!("../src/bridge.js")
            .replace("__RESOURCE_NAME__", "\"sixm-system-browser\"")
            .replace("__RESOURCE_ORIGIN__", "\"https://sixm.test.invalid\"")
            .replace(
                "window.ipc.postMessage",
                "window.chrome.webview.postMessage",
            );
        let script: Vec<u16> = script.encode_utf16().chain(Some(0)).collect();
        let init_core = core.clone();
        AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
            Box::new(move |cb| {
                init_core
                    .AddScriptToExecuteOnDocumentCreated(PCWSTR(script.as_ptr()), &cb)
                    .map_err(Into::into)
            }),
            Box::new(|status, _| status),
        )
        .map_err(|e| format!("{e:?}"))?;
        let init =
            webview2_com::ExecuteScriptCompletedHandler::create(Box::new(|status, _| status));
        let (load_tx, load_rx) = mpsc::channel();
        let mut load_token = Default::default();
        core.add_NavigationCompleted(
            &webview2_com::NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut ok = Default::default();
                    args.IsSuccess(&mut ok)?;
                    let _ = load_tx.send(ok.as_bool());
                }
                Ok(())
            })),
            &mut load_token,
        )?;
        core.Navigate(w!("https://sixm.test.invalid/index.html"))?;
        fn pump() {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        let timeout = Instant::now() + Duration::from_secs(8);
        loop {
            pump();
            if let Ok(ok) = load_rx.try_recv() {
                if !ok {
                    return Err("Directory navigation failed".into());
                }
                break;
            }
            if Instant::now() >= timeout {
                return Err("Directory navigation timed out".into());
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        surface.show(true)?;
        core.ExecuteScript(w!(r#"window.dispatchEvent(new MessageEvent('message',{data:{type:'sixm-directory',servers:[]}})); for (const k of ['pointermove','pointerdown','pointerup','click']) document.addEventListener(k,e=>chrome.webview.postMessage(JSON.stringify({event:k,id:e.target.id,x:e.clientX,y:e.clientY})),true); const r=document.getElementById('close').getBoundingClientRect(); chrome.webview.postMessage(JSON.stringify({bounds:[(r.x+r.width/2)*devicePixelRatio,(r.y+r.height/2)*devicePixelRatio],dpr:devicePixelRatio,inner:[innerWidth,innerHeight],title:document.querySelector('h1').textContent}));"#), &init)?;
        let wait = |which: &str| -> Option<serde_json::Value> {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(8) {
                pump();
                for raw in rx.try_iter() {
                    eprintln!("Browser: {raw}");
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                        if v.get(which).is_some() {
                            return Some(v);
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            None
        };
        let _ = wait("bounds").ok_or("Directory did not report visible geometry")?;
        // Use fixture coordinates independent of any browser-reported bounds.
        // SendMouseInput is local to this hidden visual; no desktop input.
        core.ExecuteScript(w!(r#"
          (() => {
            const b = document.createElement('button');
            b.style.cssText='position:fixed;right:0;bottom:0;width:24px;height:24px;z-index:2147483647';
            b.onclick=()=>chrome.webview.postMessage(JSON.stringify({edge:true}));
            document.body.appendChild(b);
            window.edgeProbe=b;
            chrome.webview.postMessage(JSON.stringify({edgeReady:true}));
          })();
        "#), &init)?;
        wait("edgeReady").ok_or("Missing corner target")?;
        for x in [0, -48] {
            assert_ne!(SetWindowPos(hwnd, null_mut(), x, 0, 0, 0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER), 0);
            assert_eq!(position.update(hwnd, &surface.controller), x != 0);
            assert_eq!(scale::surface_size(hwnd), Some(size));
            let corner = POINT { x: 1016, y: 712 };
            let none = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE;
            surface.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, none, 0, corner)?;
            surface.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON, 0, corner)?;
            surface.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP, none, 0, corner)?;
            assert_eq!(wait("edge").ok_or("Bottom right click missed")?["edge"], true);
        }
        core.ExecuteScript(w!("window.edgeProbe.remove()"), &init)?;
        // Drive the real shipped screen before exercising the ordinary directory.
        surface.size(520, 680)?;
        core.ExecuteScript(w!(r#"
          window.setupModel = (setup,joining=false) => window.dispatchEvent(new MessageEvent('message',{data:{type:'sixm-directory',servers:[],mode:'free',setup,joining}}));
          setupModel({name:'',note:null,target:null});
          const n=document.getElementById('character'), f=document.getElementById('nameForm');
          n.value='Player'; f.requestSubmit();
          document.getElementById('guideOpen').focus();
          document.getElementById('guideOpen').click();
          const guideFocused=document.activeElement.id==='guideBack';
          setupModel({name:'server update',note:null,target:null});
          const guideHeld=!document.getElementById('guide').hidden;
          const pad=action=>window.dispatchEvent(new MessageEvent('message',{data:{type:'sixm-controller',action}}));
          const page=document.getElementById('app'); pad('down');
          const guideScrolls=page.scrollHeight<=page.clientHeight || page.scrollTop>0;
          pad('back');
          const guideBack=document.getElementById('guide').hidden && !document.getElementById('welcome').hidden &&
            document.activeElement.id==='guideOpen' && n.value==='Player';
          chrome.webview.postMessage(JSON.stringify({welcomeChecks:{
            title:document.getElementById('welcomeTitle').textContent,
            directoryHidden:document.getElementById('directoryIntro').hidden && document.getElementById('directory').hidden,
            nameRejected:n.getAttribute('aria-invalid')==='true',
            help:document.getElementById('welcome').textContent.includes('/help'),
            guideFocused,guideHeld,guideBack,guideScrolls,
            fits:document.getElementById('app').scrollWidth<=innerWidth+1
          }}));
        "#), &init)?;
        let checks = wait("welcomeChecks").ok_or("First-join screen did not report its checks")?;
        assert_eq!(checks["welcomeChecks"]["title"], "Welcome to FasterMP");
        for key in [
            "directoryHidden",
            "nameRejected",
            "help",
            "fits",
            "guideFocused",
            "guideHeld",
            "guideBack",
            "guideScrolls",
        ] {
            assert_eq!(
                checks["welcomeChecks"][key], true,
                "first join check failed: {key}"
            );
        }
        core.ExecuteScript(w!(r#"
          (()=>{ setupModel({name:'Old Name',note:'Name already taken. Try a different name.',target:'Story Mode'});
          const n=document.getElementById('character'), f=document.getElementById('nameForm');
          const retry = document.getElementById('nameFeedback').textContent.includes('already taken');
          chrome.webview.postMessage(JSON.stringify({retry}));
          n.value='Alex Rivera'; n.dispatchEvent(new Event('input')); f.requestSubmit(); })();
        "#), &init)?;
        assert_eq!(wait("retry").ok_or("No name retry signal")?["retry"], true);
        let route = wait("route").ok_or("Valid name did not reach FasterMP")?;
        assert_eq!(route["route"], "name");
        assert_eq!(route["data"]["name"], "Alex Rivera");
        surface.size(1024, 720)?;
        core.ExecuteScript(w!(r#"
          window.__sixmReply(1,{ok:true});setupModel(null);
          (()=>{let checks=0;const tick=setInterval(()=>{
            if(innerWidth*devicePixelRatio<950 && ++checks<100)return;
            clearInterval(tick);
            const c=document.getElementById('close').getBoundingClientRect();
            chrome.webview.postMessage(JSON.stringify({
              bounds:[(c.x+c.width/2)*devicePixelRatio,(c.y+c.height/2)*devicePixelRatio],
              title:document.querySelector('h1').textContent,
              continued:document.getElementById('welcome').hidden && !document.getElementById('directory').hidden
            }));
          },20);})();
        "#), &init)?;
        let painted = wait("bounds").ok_or("Directory did not report visible geometry")?;
        assert_eq!(painted["continued"], true);
        assert!(
            painted["title"]
                .as_str()
                .is_some_and(|title| title.contains("Server browser"))
        );
        for _ in 0..24 {
            pump();
            std::thread::sleep(Duration::from_millis(8));
        }
        let p = POINT {
            x: painted["bounds"][0].as_f64().ok_or("missing x")? as i32,
            y: painted["bounds"][1].as_f64().ok_or("missing y")? as i32,
        };
        assert!(
            p.x > 0 && p.y > 0,
            "directory browser did not lay out its close button"
        );
        surface.mouse(
            COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
            0,
            p,
        )?;
        surface.mouse(
            COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON,
            0,
            p,
        )?;
        surface.mouse(
            COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
            0,
            p,
        )?;
        let clicked = wait("route").is_some_and(|v| v["route"] == "close");
        core.remove_NavigationCompleted(load_token)?;
        core.remove_WebResourceRequested(resources_token)?;
        core.remove_WebMessageReceived(token)?;
        drop(core);
        surface.show(false)?;
        drop(surface);
        DestroyWindow(hwnd);
        CoUninitialize();
        if !clicked {
            return Err("Composed page did not acknowledge click in the hidden test window".into());
        }
        println!(
            "PASS: owned-window composition, real FasterMP directory, routed close click, hidden and detached"
        );
    }
    Ok(())
}
#[cfg(not(windows))]
fn main() {}
