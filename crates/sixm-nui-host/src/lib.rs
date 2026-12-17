//! Composition runtime keeps COM callbacks in its own process-lifetime DLL.
#[cfg(windows)]
mod composition;
#[cfg(windows)]
#[path = "../../../mods/sixm/src/directory/assets.rs"]
mod menu_assets;
#[cfg(windows)]
mod scale;

#[cfg(windows)]
mod runtime {
    use super::composition::{Surface, verify_owner};
    use serde_json::{Value, json};
    use std::{
        ptr::null_mut,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
            mpsc::{self, Receiver, SyncSender},
        },
        thread,
        time::{Duration, Instant},
    };
    use webview2_com::{
        AddScriptToExecuteOnDocumentCreatedCompletedHandler as Init,
        CreateCoreWebView2CompositionControllerCompletedHandler as CC,
        CreateCoreWebView2EnvironmentCompletedHandler as EC, ExecuteScriptCompletedHandler,
        Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler,
        NavigationStartingEventHandler, NewWindowRequestedEventHandler,
        PermissionRequestedEventHandler, ProcessFailedEventHandler, WebMessageReceivedEventHandler,
        WebResourceRequestedEventHandler, take_pwstr,
    };
    use windows::{
        Win32::{
            Foundation::{E_POINTER, HWND, POINT},
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::Shell::SHCreateMemStream,
        },
        core::{Interface, PCWSTR, PWSTR, w},
    };
    use windows_sys::Win32::{
        Graphics::Gdi::ScreenToClient,
        System::LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
            GetModuleHandleExW,
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
            WindowsAndMessaging::*,
        },
    };

    const ROOT: &str = "https://sixm.invalid/";
    const PAGE: &str = "https://sixm.invalid/index.html";
    const CAPACITY: usize = 64 * 1024;
    const ABI: u32 = 1;

    struct Session {
        id: u64,
        cancel: Arc<AtomicBool>,
        tx: SyncSender<Value>,
        rx: Receiver<Value>,
        pending: Option<Vec<u8>>,
    }
    static SESSION: Mutex<Option<Session>> = Mutex::new(None);
    static RUNNING: AtomicBool = AtomicBool::new(false);
    struct Worker;
    impl Drop for Worker {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Release);
        }
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    #[unsafe(no_mangle)]
    pub extern "system" fn sixm_composition_abi() -> u32 {
        ABI
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn sixm_composition_start(hwnd: isize) -> u64 {
        let mut session = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        if session.is_some() || verify_owner(HWND(hwnd as _)).is_err() {
            return 0;
        }
        // The Windows loader may unload and reload FasterMP at any frame. Never
        // retain a function pointer into it. This DLL alone remains mapped.
        let mut module = null_mut();
        if unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                sixm_composition_abi as *const () as *const u16,
                &mut module,
            )
        } == 0
        {
            return 0;
        }
        if RUNNING.swap(true, Ordering::AcqRel) {
            return 0;
        }
        let (tx, requests) = mpsc::sync_channel(32);
        let (events, rx) = mpsc::sync_channel(64);
        let cancel = Arc::new(AtomicBool::new(false));
        let cur = cancel.clone();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if thread::Builder::new().name("sixm-f7-composition".into()).spawn(move || {
            let _worker = Worker;
            if let Err(reason) = run(HWND(hwnd as _), &cur, requests, &events) {
                let _ = events.try_send(json!({"op":"error","message":reason.chars().take(240).collect::<String>()}));
            }
        }).is_err() { RUNNING.store(false, Ordering::Release); return 0; }
        *session = Some(Session {
            id,
            cancel,
            tx,
            rx,
            pending: None,
        });
        id
    }

    // SAFETY: the ABI caller provides readable bytes for this synchronous copy.
    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn sixm_composition_send(
        id: u64,
        data: *const u8,
        len: usize,
    ) -> bool {
        if data.is_null() || len == 0 || len > CAPACITY {
            return false;
        }
        let Ok(v) =
            serde_json::from_slice::<Value>(unsafe { std::slice::from_raw_parts(data, len) })
        else {
            return false;
        };
        let g = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        g.as_ref()
            .filter(|s| s.id == id)
            .is_some_and(|s| s.tx.try_send(v).is_ok())
    }

    // Positive bytes copied; 0 means empty, -1 closed, -2 insufficient space.
    // SAFETY: the ABI caller provides writable bytes for the synchronous copy.
    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn sixm_composition_poll(
        id: u64,
        out: *mut u8,
        capacity: usize,
    ) -> isize {
        if out.is_null() || capacity == 0 {
            return -2;
        }
        let mut g = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = g.as_mut().filter(|s| s.id == id) else {
            return -1;
        };
        if s.pending.is_none() {
            match s.rx.try_recv() {
                Ok(v) => {
                    s.pending = serde_json::to_vec(&v).ok();
                }
                Err(mpsc::TryRecvError::Empty) => return 0,
                Err(_) => return -1,
            }
        }
        let Some(v) = s.pending.as_ref() else {
            return -1;
        };
        if v.len() > capacity {
            return -2;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(v.as_ptr(), out, v.len());
        }
        let n = v.len();
        s.pending = None;
        n as isize
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn sixm_composition_stop(id: u64) -> bool {
        let mut g = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = g.as_ref().filter(|s| s.id == id) else {
            return false;
        };
        s.cancel.store(true, Ordering::Release);
        // Drop queues immediately so a stale caller cannot operate a future
        // browser. Browser teardown continues on its own mapped STA.
        let _ = g.take();
        true
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn pump() {
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..128 {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }

    fn open(hwnd: HWND, profile: &str, cancel: &AtomicBool) -> Result<Surface, String> {
        let profile = wide(profile);
        let (tx, rx) = mpsc::channel();
        EC::wait_for_async_operation(
            Box::new(move |cb| unsafe {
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
        .map_err(|e| format!("WebView environment: {e:?}"))?;
        if cancel.load(Ordering::Acquire) {
            return Err("Closed during WebView startup".into());
        }
        let env = rx
            .recv()
            .map_err(|e| e.to_string())?
            .cast::<ICoreWebView2Environment3>()
            .map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::channel();
        CC::wait_for_async_operation(
            Box::new(move |cb| unsafe {
                env.CreateCoreWebView2CompositionController(hwnd, &cb)
                    .map_err(Into::into)
            }),
            Box::new(move |status, controller| {
                status?;
                let _ = tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER))?);
                Ok(())
            }),
        )
        .map_err(|e| format!("WebView composition controller: {e:?}"))?;
        let controller = rx.recv().map_err(|e| e.to_string())?;
        Surface::attach(hwnd, controller).map_err(|e| e.to_string())
    }

    #[derive(Default)]
    struct Pointer {
        position: Option<POINT>,
        left: bool,
        armed: bool,
        down: bool,
    }
    impl Pointer {
        fn clear(&mut self, surface: &Surface) -> windows::core::Result<()> {
            if let Some(pos) = self.position.take() {
                if self.down {
                    surface.mouse(
                        COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                        0,
                        POINT { x: -1, y: -1 },
                    )?;
                }
                surface.mouse(
                    COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                    0,
                    pos,
                )?;
            }
            *self = Self::default();
            Ok(())
        }
        // No global hooks or synthetic desktop input. Read only while the actual
        // game is foreground and this built-in page owns the menu.
        fn sample(
            &mut self,
            hwnd: HWND,
            size: (i32, i32),
            surface: &Surface,
        ) -> windows::core::Result<()> {
            let mut pos = windows_sys::Win32::Foundation::POINT::default();
            let left = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) < 0 };
            if unsafe { GetCursorPos(&mut pos) == 0 || ScreenToClient(hwnd.0, &mut pos) == 0 }
                || !super::scale::inside(size, (pos.x, pos.y))
            {
                return self.clear(surface);
            }
            let pos = POINT { x: pos.x, y: pos.y };
            if !left {
                self.armed = true;
            }
            let keys = if left && self.armed {
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON
            } else {
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE
            };
            if self.position != Some(pos) {
                surface.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, keys, 0, pos)?;
                self.position = Some(pos);
            }
            if left && !self.left && self.armed {
                surface.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, keys, 0, pos)?;
                self.down = true;
            } else if !left && self.down {
                surface.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP, keys, 0, pos)?;
                self.down = false;
            }
            self.left = left;
            Ok(())
        }
    }

    fn run(
        hwnd: HWND,
        cancel: &AtomicBool,
        requests: Receiver<Value>,
        events: &SyncSender<Value>,
    ) -> Result<(), String> {
        super::scale::bind_surface_thread(hwnd.0)?;
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
            .map_err(|e| e.to_string())?;
        let _apartment = Apartment;
        let profile = tempfile::Builder::new()
            .prefix("sixm-composition-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let surface = open(hwnd, &profile.path().to_string_lossy(), cancel)?;
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        let res = || -> windows::core::Result<()> {
            unsafe {
                let core = surface.controller.CoreWebView2()?;
                let settings = core.Settings()?;
                settings.SetAreDevToolsEnabled(false)?;
                settings.SetAreDefaultContextMenusEnabled(false)?;
                settings.SetAreHostObjectsAllowed(false)?;
                settings.SetAreDefaultScriptDialogsEnabled(false)?;
                if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
                    s.SetAreBrowserAcceleratorKeysEnabled(false)?;
                }
                if let Ok(c) = surface.controller.cast::<ICoreWebView2Controller2>() {
                    c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                        A: 0,
                        R: 0,
                        G: 0,
                        B: 0,
                    })?;
                }
                let mut token = Default::default();
                core.add_NavigationStarting(
                    &NavigationStartingEventHandler::create(Box::new(|_, a| {
                        if let Some(a) = a {
                            let mut uri = PWSTR::null();
                            a.Uri(&mut uri)?;
                            a.SetCancel(take_pwstr(uri) != PAGE)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                core.add_NewWindowRequested(
                    &NewWindowRequestedEventHandler::create(Box::new(|_, a| {
                        if let Some(a) = a {
                            a.SetHandled(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                core.add_PermissionRequested(
                    &PermissionRequestedEventHandler::create(Box::new(|_, a| {
                        if let Some(a) = a {
                            a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;

                let env = core.cast::<ICoreWebView2_2>()?.Environment()?;
                core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
                core.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_, a| {
                    if let Some(a) = a {
                        let req = a.Request()?;
                        let mut uri = PWSTR::null(); req.Uri(&mut uri)?;
                        let mut method = PWSTR::null(); req.Method(&mut method)?;
                        let uri = take_pwstr(uri);
                        let method = take_pwstr(method);
                        let path = if method == "GET" { uri.strip_prefix(ROOT) } else { None };
                        let file = path.and_then(super::menu_assets::file);
                        let response = if let Some((bytes, ty)) = file {
                            let stream = SHCreateMemStream(Some(bytes)).ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                            let headers = wide(&format!("Content-Type: {ty}\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'none'; base-uri 'none'; object-src 'none'; frame-src 'none'; form-action 'none'\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store"));
                            env.CreateWebResourceResponse(&stream, 200, w!("OK"), PCWSTR(headers.as_ptr()))?
                        } else { env.CreateWebResourceResponse(None, 404, w!("Not Found"), PCWSTR::null())? };
                        a.SetResponse(&response)?;
                    }
                    Ok(())
                })), &mut token)?;

                let nav = events.clone();
                let ready = Arc::new(AtomicBool::new(false));
                let navigated = ready.clone();
                core.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, a| {
                    if let Some(a) = a {
                        let mut ok = Default::default(); a.IsSuccess(&mut ok)?;
                        navigated.store(ok.as_bool(), Ordering::Release);
                        let _ = nav.try_send(if ok.as_bool() { json!({"op":"ready"}) } else { json!({"op":"error","message":"Could not load the built-in directory"}) });
                    }
                    Ok(())
                })), &mut token)?;
                let failed = Arc::new(AtomicBool::new(false));
                let flag = failed.clone();
                core.add_ProcessFailed(
                    &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                        flag.store(true, Ordering::Release);
                        Ok(())
                    })),
                    &mut token,
                )?;
                let calls = events.clone();
                let accepting = Arc::new(AtomicBool::new(false));
                let gate = accepting.clone();
                core.add_WebMessageReceived(
                    &WebMessageReceivedEventHandler::create(Box::new(move |_, a| {
                        if !gate.load(Ordering::Acquire) {
                            return Ok(());
                        }
                        if let Some(a) = a {
                            let mut src = PWSTR::null();
                            a.Source(&mut src)?;
                            if take_pwstr(src) != PAGE {
                                return Ok(());
                            }
                            let mut body = PWSTR::null();
                            a.TryGetWebMessageAsString(&mut body)?;
                            let body = take_pwstr(body);
                            if body.len() > 36 * 1024 {
                                return Ok(());
                            }
                            if let Ok(v) = serde_json::from_str::<Value>(&body) {
                                let id = v["id"].as_u64().unwrap_or(0);
                                let route = v["route"].as_str().unwrap_or("");
                                if id == 0
                                    || id > 9_007_199_254_740_991
                                    || !matches!(
                                        route,
                                        "close"
                                            | "refresh"
                                            | "classic"
                                            | "join"
                                            | "switch"
                                            | "name"
                                            | "back"
                                            | "accept"
                                    )
                                {
                                    return Ok(());
                                }
                                let _ = calls.try_send(
                                    json!({"op":"call","id":id,"route":route,"data":v["data"]}),
                                );
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let bridge = include_str!("bridge.js")
                    .replace("__RESOURCE_NAME__", "\"sixm-system-browser\"")
                    .replace("__RESOURCE_ORIGIN__", "\"https://sixm.invalid\"")
                    .replace(
                        "window.ipc.postMessage",
                        "window.chrome.webview.postMessage",
                    );
                let bridge = wide(&bridge);
                let init = core.clone();
                Init::wait_for_async_operation(
                    Box::new(move |cb| {
                        init.AddScriptToExecuteOnDocumentCreated(PCWSTR(bridge.as_ptr()), &cb)
                            .map_err(Into::into)
                    }),
                    Box::new(|s, _| s),
                )
                .map_err(|e| {
                    windows::core::Error::new(windows::Win32::Foundation::E_FAIL, format!("{e:?}"))
                })?;
                if cancel.load(Ordering::Acquire) {
                    return Ok(());
                }
                let completed = ExecuteScriptCompletedHandler::create(Box::new(|s, _| s));
                core.Navigate(w!("https://sixm.invalid/index.html"))?;
                let mut visible = false;
                let mut shown = false;
                let mut keyboard = false;
                let mut suspended = false;
                let mut pointer = Pointer::default();
                let mut focused = false;
                let mut position = super::scale::ParentPosition::default();
                let mut size = (0, 0);
                let mut scale = super::scale::MenuScale::new(&surface.controller, false);
                let created = Instant::now();
                loop {
                    pump();
                    if cancel.load(Ordering::Acquire) || verify_owner(hwnd).is_err() {
                        return Ok(());
                    }
                    if failed.load(Ordering::Acquire)
                        || (!ready.load(Ordering::Acquire)
                            && created.elapsed() > Duration::from_secs(15))
                    {
                        return Err(windows::core::Error::new(
                            windows::Win32::Foundation::E_FAIL,
                            "Composition browser unavailable",
                        ));
                    }
                    for _ in 0..16 {
                        let v = match requests.try_recv() {
                            Ok(v) => v,
                            Err(mpsc::TryRecvError::Empty) => break,
                            Err(_) => return Ok(()),
                        };
                        match v["op"].as_str().unwrap_or("") {
                            "visibility" => visible = v["value"] == true,
                            "focus" => keyboard = v["key"] == true,
                            "suspend" => suspended = v["value"] == true,
                            "msg" => {
                                let js = wide(&format!(
                                    "window.dispatchEvent(new MessageEvent('message',{{data:{}}}));",
                                    v["data"]
                                ));
                                core.ExecuteScript(PCWSTR(js.as_ptr()), &completed)?;
                            }
                            "reply" => {
                                if let Some(id) = v["id"].as_u64() {
                                    let js =
                                        wide(&format!("window.__sixmReply?.({id},{});", v["data"]));
                                    core.ExecuteScript(PCWSTR(js.as_ptr()), &completed)?;
                                }
                            }
                            "mouse" if shown && accepting.load(Ordering::Acquire) => {
                                let kind = match v["kind"].as_str().unwrap_or("") {
                                    "move" => COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
                                    "leave" => COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                                    "down" => COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
                                    "up" => COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
                                    "wheel" => COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL,
                                    _ => continue,
                                };
                                let point = POINT {
                                    x: v["x"].as_i64().unwrap_or(-1) as i32,
                                    y: v["y"].as_i64().unwrap_or(-1) as i32,
                                };
                                let keys = if v["left"] == true {
                                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON
                                } else {
                                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE
                                };
                                surface.mouse(
                                    kind,
                                    keys,
                                    v["wheel"].as_i64().unwrap_or(0) as u32,
                                    point,
                                )?;
                            }
                            _ => {}
                        }
                    }
                    let minimized = IsIconic(hwnd.0) != 0;
                    let active =
                        !minimized && GetAncestor(GetForegroundWindow(), GA_ROOT) == hwnd.0;
                    if let Some(client) = super::scale::surface_size(hwnd.0)
                        && client != size
                    {
                        size = client;
                        surface.size(size.0, size.1)?;
                    }
                    position.update(hwnd.0, &surface.controller);
                    let show = visible
                        && !suspended
                        && ready.load(Ordering::Acquire)
                        && !minimized
                        && size.0 > 0
                        && size.1 > 0;
                    if show && let Some(scale) = &mut scale {
                        scale.update(size);
                    }
                    let input = show && active;
                    accepting.store(input, Ordering::Release);
                    if shown != show {
                        surface.show(show)?;
                        shown = show;
                    }
                    if input {
                        pointer.sample(hwnd, size, &surface)?;
                    } else {
                        // Drop any mouse-down state on blur. The menu still
                        // tracks the host z-order without stealing focus.
                        let _ = pointer.clear(&surface);
                    }
                    let focus = input && keyboard;
                    if focus != focused {
                        if focus {
                            surface
                                .controller
                                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
                        }
                        focused = focus;
                    }
                    thread::sleep(Duration::from_millis(if shown { 8 } else { 20 }));
                }
            }
        };
        res().map_err(|e| e.to_string())
    }
}
