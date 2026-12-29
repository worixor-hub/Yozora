//! Yozora Windows host — Phase 2 scaffold.
//!
//! Port of Program.cs + MainForm.cs (window/env/internal-page layer):
//!   * single-threaded App state in a Box off GWLP_USERDATA, plain GetMessage loop
//!   * one shared WebView2 environment on <profile>/Web
//!   * two child HWND panes (bar 90×scale top / app fills rest) mirroring WinForms docking
//!   * bar + app internal webviews, profile "interface", virtual-host mappings DenyCors
//!   * WebMessageReceived bridge with WM_APP-deferred command dispatch (C# BeginInvoke)
//!   * DWM dark titlebar + caption colour 0x00200f0d, mutex Local\YozoraBrowser
//!
//! Scaffold stubs: bar "ready" → full default state push + toast; app "ready" → data
//! stub. Unknown commands echo as a toast so the round trip is visible. Real tab
//! management / Guard / Persist come in Phase 2 step 2.

#![windows_subsystem = "windows"]

use std::{collections::VecDeque, sync::mpsc};

use serde_json::{json, Value};
use windows::{
    core::{w, Interface, PWSTR},
    Win32::{
        Foundation::{
            ERROR_ALREADY_EXISTS, E_POINTER, HINSTANCE, HWND, LRESULT, LPARAM, POINT, RECT,
            WPARAM,
        },
        Graphics::{Dwm::DwmSetWindowAttribute, Gdi},
        System::{Com, Com::*, LibraryLoader, Threading},
        UI::{
            HiDpi,
            Input::KeyboardAndMouse,
            WindowsAndMessaging::{self, MSG, MINMAXINFO, WNDCLASSW},
        },
    },
};
// The COREWEBVIEW2_* consts live inside the same Microsoft module (sys bindings are
// include!'d under it), so the glob below brings them in too.
use webview2_com::{
    CoTaskMemPWSTR,
    CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::*,
    NewWindowRequestedEventHandler,
    NavigationStartingEventHandler,
    PermissionRequestedEventHandler,
    WebMessageReceivedEventHandler,
};

// Host→JS string marshalling: PWSTR from CoTaskMemAlloc, freed after the call.
// (webview2-com's CoTaskMemPWSTR is an RAII guard whose Drop frees — a plain
// CoTaskMemFree at the call site is equivalent and avoids lifetime games.)
fn wstr(s: &str) -> windows::core::PWSTR {
    unsafe { windows::core::PWSTR::from_raw(Com::CoTaskMemAlloc((s.len() + 1) * 2).cast()) }
}

// Encode to UTF-16 first: `s.as_ptr()` is a byte pointer (align 1) and `s.len()`
// is the BYTE length — copying it as u16 elements trips copy_nonoverlapping's
// alignment precondition and over-copies for non-ASCII. wstr() allocates
// (len+1)*2 bytes, which always fits utf16_len*2 + 2.
unsafe fn set_wstr(pwstr: windows::core::PWSTR, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        std::ptr::copy_nonoverlapping(units.as_ptr(), pwstr.0.cast::<u16>(), units.len());
        *pwstr.as_ptr().add(units.len()) = 0;
    }
}

unsafe fn free_wstr(pwstr: windows::core::PWSTR) {
    Com::CoTaskMemFree(Some(pwstr.0.cast()));
}

use yozora_core::store::Store;

const WM_YOZORA: u32 = WindowsAndMessaging::WM_APP + 1;
const BAR_HEIGHT: f32 = 90.0; // C# MainForm.BarHeight

// ---------- error plumbing (startup failures surface as a MessageBox, like Program.cs) ----------

#[derive(Debug)]
struct Fail(String);

impl From<windows::core::Error> for Fail {
    fn from(e: windows::core::Error) -> Self {
        Fail(e.message().to_string())
    }
}
impl From<webview2_com::Error> for Fail {
    fn from(e: webview2_com::Error) -> Self {
        Fail(e.to_string())
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail(e.to_string())
    }
}
type R<T> = std::result::Result<T, Fail>;

// ---------- app state ----------

/// One internal (trusted) webview: controller + its CoreWebView2.
struct Internal {
    #[allow(dead_code)]
    controller: ICoreWebView2Controller,
    core: ICoreWebView2,
}

struct App {
    hwnd: HWND,
    bar_pane: HWND,
    app_pane: HWND,
    scale: f32,
    /// Non-client deltas (window rect − client rect), for WM_GETMINMAXINFO.
    chrome_w: i32,
    chrome_h: i32,
    thread_id: u32,
    store: Store,
    ui_folder: String,
    media_folder: String,
    #[allow(dead_code)]
    env: Option<ICoreWebView2Environment>,
    bar: Option<Internal>,
    appw: Option<Internal>,
    bar_ready: bool,
    app_ready: bool,
    destroyed: bool,
    /// Commands deferred out of WebView2 event callbacks (C# BeginInvoke), drained
    /// in the message loop on WM_YOZORA. Closures may push more; drain until empty.
    queue: VecDeque<Box<dyn FnOnce()>>,
}

// ---------- entry point ----------

fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let _ = unsafe { HiDpi::SetProcessDpiAwareness(HiDpi::PROCESS_PER_MONITOR_DPI_AWARE) };

    // Single instance, exactly like Program.cs: Local\YozoraBrowser.
    let mutex = unsafe { Threading::CreateMutexW(None, true, w!("Local\\YozoraBrowser")) }.ok();
    if mutex.is_some()
        && unsafe { windows::Win32::Foundation::GetLastError() }.0
            == ERROR_ALREADY_EXISTS.0
    {
        unsafe {
            let text = wstr("Yozora is already running.");
            set_wstr(text, "Yozora is already running.");
            WindowsAndMessaging::MessageBoxW(
                None,
                text,
                w!("Yozora"),
                WindowsAndMessaging::MB_OK,
            );
            free_wstr(text);
        }
        return;
    }

    if let Err(e) = run() {
        unsafe {
            let text = format!("Yozora could not start:\n{}", e.0); // C# MainForm Load-handler box
            let pw = wstr(&text);
            set_wstr(pw, &text);
            WindowsAndMessaging::MessageBoxW(
                None,
                pw,
                w!("Yozora"),
                WindowsAndMessaging::MB_OK | WindowsAndMessaging::MB_ICONERROR,
            );
            free_wstr(pw);
        }
    }
}

fn run() -> R<()> {
    // ---- profile folders (Program.cs: %LOCALAPPDATA%\Yozora) ----
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let profile = std::path::PathBuf::from(local).join("Yozora");
    let store = Store::open(&profile)?;
    let web_folder = profile.join("Web");
    let media_folder = profile.join("Wallpapers");
    std::fs::create_dir_all(&web_folder)?;
    std::fs::create_dir_all(&media_folder)?;

    // ui folder: next to the exe (release layout), falling back to the manifest dir
    // so a bare build run works before rs/app/ui is copied into target/.
    let exe_ui = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("ui")))
        .unwrap_or_default();
    let manifest_ui = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui");
    let candidates = [exe_ui, manifest_ui];
    let ui_folder = candidates
        .iter()
        .find(|d| d.join("bar.html").exists())
        .ok_or_else(|| Fail("ui/ folder not found next to the executable".into()))?;

    // ---- window (MainForm ctor: 1200×780×scale centred, min 640×420×scale) ----
    let dpi = unsafe { HiDpi::GetDpiForSystem() };
    let scale = dpi as f32 / 96.0;

    let ptr = unsafe {
        // COLORREF is 0x00BBGGRR: RGB(14,16,32) → 0x0020100E.
        let brush = Gdi::CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0020100E));
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hbrBackground: brush,
            lpszClassName: w!("YozoraMain"),
            ..Default::default()
        };
        if WindowsAndMessaging::RegisterClassW(&class) == 0 {
            return Err(Fail("RegisterClassW failed".into()));
        }
        let pane_class = WNDCLASSW {
            lpfnWndProc: Some(pane_proc),
            hbrBackground: brush,
            lpszClassName: w!("YozoraPane"),
            ..Default::default()
        };
        if WindowsAndMessaging::RegisterClassW(&pane_class) == 0 {
            return Err(Fail("RegisterClassW(pane) failed".into()));
        }

        // Centre on the primary monitor's work area (FormStartPosition.CenterScreen).
        let mon = Gdi::MonitorFromPoint(POINT { x: 0, y: 0 }, Gdi::MONITOR_DEFAULTTONEAREST);
        let mut mon_info = Gdi::MONITORINFO {
            cbSize: std::mem::size_of::<Gdi::MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = Gdi::GetMonitorInfoW(mon, &mut mon_info);
        let wa = mon_info.rcWork;

        let w = (1200.0 * scale) as i32;
        let h = (780.0 * scale) as i32;
        let x = wa.left + ((wa.right - wa.left - w) / 2).max(0);
        let y = wa.top + ((wa.bottom - wa.top - h) / 2).max(0);

        let hinst: Option<HINSTANCE> = LibraryLoader::GetModuleHandleW(None)
            .ok()
            .map(|h| HINSTANCE(h.0));
        let hwnd = WindowsAndMessaging::CreateWindowExW(
            Default::default(),
            w!("YozoraMain"),
            w!("Yozora"),
            WindowsAndMessaging::WS_OVERLAPPEDWINDOW
                | WindowsAndMessaging::WS_CLIPCHILDREN
                | WindowsAndMessaging::WS_CLIPSIBLINGS,
            x,
            y,
            w,
            h,
            None,
            None,
            hinst,
            None,
        )?;

        // DWM: dark titlebar (attr 20) + Win11 caption colour (attr 35), raw 0x00BBGGRR
        // exactly as MainForm's Load handler writes it.
        let mut dark = 1i32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            gdi_dwm_attr(20),
            std::ptr::addr_of_mut!(dark).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let mut caption = 0x00200f0di32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            gdi_dwm_attr(35),
            std::ptr::addr_of_mut!(caption).cast(),
            std::mem::size_of::<i32>() as u32,
        );

        // Non-client deltas for the minimum tracking size.
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        let _ = WindowsAndMessaging::GetWindowRect(hwnd, &mut wr);
        let _ = WindowsAndMessaging::GetClientRect(hwnd, &mut cr);

        // Two child panes mirroring WinForms docking (bar Dock.Top height 90×scale, page Fill).
        let bar_pane = WindowsAndMessaging::CreateWindowExW(
            Default::default(),
            w!("YozoraPane"),
            w!(""),
            WindowsAndMessaging::WS_CHILD | WindowsAndMessaging::WS_VISIBLE | WindowsAndMessaging::WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            Some(hwnd),
            None,
            hinst,
            None,
        )?;
        let app_pane = WindowsAndMessaging::CreateWindowExW(
            Default::default(),
            w!("YozoraPane"),
            w!(""),
            WindowsAndMessaging::WS_CHILD | WindowsAndMessaging::WS_VISIBLE | WindowsAndMessaging::WS_CLIPCHILDREN,
            0,
            10,
            10,
            10,
            Some(hwnd),
            None,
            hinst,
            None,
        )?;

        let app = Box::new(App {
            hwnd,
            bar_pane,
            app_pane,
            scale,
            chrome_w: wr.right - wr.left - (cr.right - cr.left),
            chrome_h: wr.bottom - wr.top - (cr.bottom - cr.top),
            thread_id: Threading::GetCurrentThreadId(),
            store,
            ui_folder: ui_folder.display().to_string(),
            media_folder: media_folder.display().to_string(),
            env: None,
            bar: None,
            appw: None,
            bar_ready: false,
            app_ready: false,
            destroyed: false,
            queue: VecDeque::new(),
        });
        let ptr = Box::into_raw(app);
        WindowsAndMessaging::SetWindowLongPtrW(
            hwnd,
            WindowsAndMessaging::GWLP_USERDATA,
            ptr as isize,
        );

        layout(ptr);
        let _ = WindowsAndMessaging::ShowWindow(hwnd, WindowsAndMessaging::SW_SHOW);
        let _ = Gdi::UpdateWindow(hwnd);
        // Focus the app pane so its webview receives keys (C# bar/app focus dance).
        let _ = KeyboardAndMouse::SetFocus(Some(app_pane));
        ptr
    };

    // ---- shared environment on <profile>/Web (one for bar + app + later site tabs) ----
    let env = create_environment(&web_folder.display().to_string())?;
    unsafe { (*ptr).env = Some(env.clone()) };

    // ---- internal webviews: bar then app, profile "interface" (InitInternal order) ----
    for &(pane_sel, file) in &[(0u8, "bar.html"), (1, "app.html")] {
        let pane = unsafe { if pane_sel == 0 { (*ptr).bar_pane } else { (*ptr).app_pane } };
        let internal = create_controller(&env, pane, Some("interface"), false)?;
        init_internal(ptr, &internal.core, file)?;
        unsafe {
            if pane_sel == 0 {
                (*ptr).bar = Some(internal);
            } else {
                (*ptr).appw = Some(internal);
            }
        }
    }

    // ---- message loop: drain deferred commands on WM_YOZORA, else GetMessage ----
    let mut msg = MSG::default();
    let res = loop {
        let mut ran = false;
        while !unsafe { (*ptr).destroyed } {
            let Some(f) = (unsafe { (*ptr).queue.pop_front() }) else { break };
            f();
            ran = true;
        }
        if unsafe { (*ptr).destroyed } {
            break Ok(());
        }
        if ran {
            continue; // handlers may queue more (commands can toast/push state)
        }
        let got = unsafe { WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0) }.0;
        match got {
            -1 => break Err(Fail("GetMessage failed".into())),
            0 => break Ok(()),
            _ => {
                if msg.message != WM_YOZORA {
                    unsafe {
                        let _ = WindowsAndMessaging::TranslateMessage(&msg);
                        WindowsAndMessaging::DispatchMessageW(&msg);
                    }
                }
            }
        }
    };
    // Reclaim App only after the loop exits so WM_DESTROY never frees under ptr.
    unsafe { drop(Box::from_raw(ptr)) };
    res
}

/// DWMWINDOWATTRIBUTE by number (20 = use dark mode, 35 = caption colour on Win11).
fn gdi_dwm_attr(n: i32) -> windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE {
    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(n)
}

// ---------- window / panes ----------

/// Reposition both child panes and re-bound the controllers (WM_SIZE + init).
fn layout(ptr: *mut App) {
    unsafe {
        let app = &*ptr;
        let mut rc = RECT::default();
        let _ = WindowsAndMessaging::GetClientRect(app.hwnd, &mut rc);
        let bar_h = (BAR_HEIGHT * app.scale) as i32;
        let flags = WindowsAndMessaging::SWP_NOZORDER | WindowsAndMessaging::SWP_NOACTIVATE;
        let _ = WindowsAndMessaging::SetWindowPos(app.bar_pane, None, 0, 0, rc.right, bar_h, flags);
        let _ = WindowsAndMessaging::SetWindowPos(
            app.app_pane,
            None,
            0,
            bar_h,
            rc.right,
            rc.bottom - bar_h,
            flags,
        );
        if let Some(b) = &app.bar {
            let _ = b.controller.SetBounds(RECT { left: 0, top: 0, right: rc.right, bottom: bar_h });
        }
        if let Some(a) = &app.appw {
            let _ = a.controller.SetBounds(RECT { left: 0, top: 0, right: rc.right, bottom: rc.bottom - bar_h });
        }
    }
}

extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WindowsAndMessaging::WM_SIZE | WindowsAndMessaging::WM_GETMINMAXINFO => {
                let data =
                    WindowsAndMessaging::GetWindowLongPtrW(hwnd, WindowsAndMessaging::GWLP_USERDATA);
                if data == 0 {
                    return WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp);
                }
                if msg == WindowsAndMessaging::WM_SIZE {
                    layout(data as *mut App);
                } else {
                    let app = &*(data as *const App);
                    let mmi = &mut *(lp.0 as *mut MINMAXINFO);
                    let s = app.scale;
                    mmi.ptMinTrackSize = windows::Win32::Foundation::POINT {
                        x: (640.0 * s) as i32 + app.chrome_w,
                        y: (420.0 * s) as i32 + app.chrome_h,
                    };
                }
                WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp)
            }
            WindowsAndMessaging::WM_CLOSE => {
                let _ = WindowsAndMessaging::DestroyWindow(hwnd);
                LRESULT(0)
            }
            WindowsAndMessaging::WM_DESTROY => {
                // Close controllers and mark destroyed; main() drops the App box after the loop exits.
                let data =
                    WindowsAndMessaging::GetWindowLongPtrW(hwnd, WindowsAndMessaging::GWLP_USERDATA);
                if data != 0 {
                    WindowsAndMessaging::SetWindowLongPtrW(hwnd, WindowsAndMessaging::GWLP_USERDATA, 0);
                    let app = &mut *(data as *mut App);
                    app.destroyed = true;
                    app.queue.clear();
                    for slot in [app.bar.take(), app.appw.take()] {
                        if let Some(i) = slot {
                            let _ = i.controller.Close();
                        }
                    }
                }
                WindowsAndMessaging::PostQuitMessage(0);
                LRESULT(0)
            }
            _ => WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

extern "system" fn pane_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    unsafe { WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp) }
}

// ---------- WebView2 creation (sample.rs wait_for_async_operation + mpsc pattern) ----------

fn create_environment(folder: &str) -> R<ICoreWebView2Environment> {
    let (tx, rx) = mpsc::channel();
    let folder_owned = String::from(folder);
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            // P0 (browser exe folder) and options both None; Param is blanket-impl'd
            // for Option<&T>, so any type name works as the None placeholder.
            let pw = wstr(&folder_owned);
            set_wstr(pw, &folder_owned);
            let r = CreateCoreWebView2EnvironmentWithOptions(
                Option::<&windows::core::PCWSTR>::None,
                pw,
                Option::<&ICoreWebView2EnvironmentOptions>::None,
                &handler,
            )
            .map_err(webview2_com::Error::WindowsError);
            free_wstr(pw);
            r
        }),
        Box::new(move |error_code, environment| {
            error_code?;
            tx.send(environment.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                .expect("send over mpsc channel");
            Ok(())
        }),
    )?;
    rx.recv()
        .map_err(|_| Fail("environment creation: send error".into()))?
        .map_err(Fail::from)
}

fn create_controller(
    env: &ICoreWebView2Environment,
    pane: HWND,
    profile: Option<&str>,
    private: bool,
) -> R<Internal> {
    let (tx, rx) = mpsc::channel();
    // Environment version 10 gives controller options (profile name / in-private).
    // Options are re-created per controller so the object is never shared.
    let env10: ICoreWebView2Environment10 = env.cast::<ICoreWebView2Environment10>()?;
    let opts = unsafe { env10.CreateCoreWebView2ControllerOptions()? };
    if let Some(name) = profile {
        unsafe {
            let pw = wstr(name);
            set_wstr(pw, name);
            let r = opts.SetProfileName(pw);
            free_wstr(pw);
            r?;
        }
    }
    if private {
        unsafe { opts.SetIsInPrivateModeEnabled(true)? };
    }
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env10.CreateCoreWebView2ControllerWithOptions(pane, &opts, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code, controller| {
            error_code?;
            tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                .expect("send over mpsc channel");
            Ok(())
        }),
    )?;
    let controller = rx.recv()
        .map_err(|_| Fail("controller creation: send error".into()))??;

    // Bounds + visible, then CoreWebView2.
    unsafe {
        let mut rc = RECT::default();
        let _ = WindowsAndMessaging::GetClientRect(pane, &mut rc);
        controller.SetBounds(RECT { left: 0, top: 0, right: rc.right, bottom: rc.bottom })?;
        controller.SetIsVisible(true)?;
    }
    let core = unsafe { controller.CoreWebView2()? };
    Ok(Internal { controller, core })
}

// ---------- internal (trusted) page setup — port of MainForm.InitInternal ----------

fn init_internal(ptr: *mut App, core: &ICoreWebView2, file: &str) -> R<()> {
    let from_bar = file == "bar.html";
    let (ui_folder, media_folder) =
        unsafe { ((*ptr).ui_folder.clone(), (*ptr).media_folder.clone()) };
    let home = format!("https://{}/", yozora_core::nav::INTERNAL_HOST);

    unsafe {
        // Virtual-host mappings, DenyCors on both.
        // Debug flag read once per init_internal call.
        let dbg = std::env::var("YOZORA_DEBUG").is_ok();
        let internal_host = wstr(yozora_core::nav::INTERNAL_HOST);
        set_wstr(internal_host, yozora_core::nav::INTERNAL_HOST);
        let media_host = wstr(yozora_core::nav::MEDIA_HOST);
        set_wstr(media_host, yozora_core::nav::MEDIA_HOST);
        let ui_path = wstr(&ui_folder);
        set_wstr(ui_path, &ui_folder);
        let media_path = wstr(&media_folder);
        set_wstr(media_path, &media_folder);
        // SetVirtualHostNameToFolderMapping lives on ICoreWebView2_3 (bindings.rs:43060).
        let core_vh = core.cast::<ICoreWebView2_3>()?;
        let r1 = core_vh.SetVirtualHostNameToFolderMapping(
            internal_host,
            ui_path,
            COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
        );
        let r2 = core_vh.SetVirtualHostNameToFolderMapping(
            media_host,
            media_path,
            COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
        );
        free_wstr(internal_host);
        free_wstr(media_host);
        free_wstr(ui_path);
        free_wstr(media_path);
        if dbg {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("yozora-debug.log"))
            {
                let _ = writeln!(f, "MAPPING ui={ui_folder} media={media_folder} r1={r1:?} r2={r2:?}");
            }
        }
        r1?;
        r2?;

        // Settings off (InitInternal list).
        let settings = core.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;

        // Navigation lock: only the internal home URL.
        let mut token = 0;
        let home_nav = home.clone();
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR(std::ptr::null_mut());
                    if args.Uri(&mut uri).is_ok() {
                        let u = CoTaskMemPWSTR::from(uri).to_string();
                        if !u.starts_with(&home_nav) {
                            args.SetCancel(true)?;
                        }
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        // New windows handled (never opened from an internal page).
        let mut token = 0;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_sender, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Permissions denied.
        let mut token = 0;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_sender, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Bridge: WebMessageReceived → parse {c,a,b} → defer via WM_YOZORA.
        let mut token = 0;
        let home_src = home.clone();
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    // Source check like C#: only honour messages from the internal page.
                    let mut src = PWSTR(std::ptr::null_mut());
                    if args.Source(&mut src).is_ok() {
                        let source = CoTaskMemPWSTR::from(src).to_string();
                        if !source.starts_with(&home_src) {
                            return Ok(());
                        }
                    }
                    let mut message = PWSTR(std::ptr::null_mut());
                    if args.WebMessageAsJson(&mut message).is_ok() {
                        let text = CoTaskMemPWSTR::from(message).to_string();
                        if std::env::var("YOZORA_DEBUG").is_ok() {
                            use std::io::Write;
                            if let Ok(mut f) = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(std::env::temp_dir().join("yozora-debug.log"))
                            {
                                let _ = writeln!(f, "MSG from_bar={from_bar}: {text}");
                            }
                        }
                        let (c, a, b) = parse_message(&text);
                        // Single-threaded: the raw pointer IS the shared app state.
                        (*ptr).queue.push_back(Box::new(move || {
                            command(ptr, from_bar, c, a, b);
                        }));
                        let _ = WindowsAndMessaging::PostThreadMessageW(
                            (*ptr).thread_id,
                            WM_YOZORA,
                            WPARAM::default(),
                            LPARAM::default(),
                        );
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        if std::env::var("YOZORA_DEBUG").is_ok() {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("yozora-debug.log"))
            {
                let _ = writeln!(f, "NAVIGATE {file} -> {}{file}", home);
            }
        }
        let url = format!("{home}{file}");
        let pw = wstr(&url);
        set_wstr(pw, &url);
        let r = core.Navigate(pw);
        free_wstr(pw);
        if std::env::var("YOZORA_DEBUG").is_ok() {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("yozora-debug.log"));
            if let Ok(ref mut f) = &mut f {
                let _ = writeln!(f, "NAVIGATE {file} -> {url} result={r:?}");
            }
        }
    }
    Ok(())
}

// ---------- bridge: JS → host ----------

/// C# Str(): missing/null → "", anything else Convert.ToString.
fn str_field(v: &Value, key: &str) -> String {
    match v.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn parse_message(text: &str) -> (String, String, String) {
    match serde_json::from_str::<Value>(text) {
        Ok(v) if v.is_object() => (
            str_field(&v, "c"),
            str_field(&v, "a"),
            str_field(&v, "b"),
        ),
        _ => (String::new(), String::new(), String::new()),
    }
}

// ---------- bridge: host → JS + scaffold stubs ----------

fn post(core: &ICoreWebView2, value: &Value) {
    let text = value.to_string();
    unsafe {
        let pw = wstr(&text);
        set_wstr(pw, &text);
        let _ = core.PostWebMessageAsJson(pw);
        free_wstr(pw);
    }
}

fn toast(app: &mut App, text: &str) {
    if app.bar_ready {
        if let Some(b) = &app.bar {
            post(&b.core, &json!({ "t": "toast", "text": text }));
        }
    }
}

/// One home tab entry — the scaffold's only tab until Phase 2 step 2.
fn tab_stub(id: i64) -> Value {
    json!({
        "id": id, "title": "", "url": "", "isPrivate": false, "pinned": false,
        "loading": false, "icon": "", "audio": false, "muted": false
    })
}

/// Full default state push (bar.js render() reads every key unguarded).
fn push_state(app: &mut App) {
    let Some(b) = app.bar.as_ref() else { return };
    if !app.bar_ready {
        return;
    }
    let d = &app.store.data;
    post(
        &b.core,
        &json!({
            "t": "state",
            "lang": d.settings.lang,
            "accent": d.settings.accent,
            "tabs": [tab_stub(1)],
            "active": 1,
            "url": "",
            "isPrivate": false,
            "loading": false,
            "canBack": false,
            "canForward": false,
            "bookmarked": false,
            "secure": false,
            "web": false,
            "suggestions": [],
            "adblock": d.settings.adblock,
            // C#: adblock && !allowAds.Contains(pageHost); pageHost is "" on the home tab.
            "shielded": d.settings.adblock && !d.settings.allow_ads.iter().any(|h| h.is_empty()),
            "blocked": 0
        }),
    );
}

/// Data stub for app.js (settings/notes/shortcuts/groups/reading come from the live store).
fn push_app(app: &mut App) {
    let Some(a) = app.appw.as_ref() else { return };
    if !app.app_ready {
        return;
    }
    let d = &app.store.data;
    post(
        &a.core,
        &json!({
            "t": "data",
            "view": "home",
            "isPrivate": false,
            "settings": serde_json::to_value(&d.settings).unwrap_or(Value::Null),
            "bookmarks": [],
            "history": [],
            "sources": [],
            "importing": false,
            "importResult": "",
            "rules": 0,
            "updating": false,
            "reading": d.reading,
            "shortcuts": d.shortcuts,
            "groups": d.groups,
            "notes": d.notes,
            "tabs": [tab_stub(1)],
            "blocked": "",
            "startup": false
        }),
    );
}

// ---------- command dispatch (scaffold layer; full port in Phase 2 step 6) ----------

fn command(ptr: *mut App, from_bar: bool, c: String, a: String, b: String) {
    let app = unsafe { &mut *ptr };
    match c.as_str() {
        "ready" => {
            if from_bar {
                app.bar_ready = true;
                push_state(app);
                toast(app, "host echo ok");
            } else {
                app.app_ready = true;
                push_app(app);
            }
        }
        // Scaffold proof: every other command echoes as a toast so the round trip is
        // visible (click Home/Back/etc. in the bar). Removed with the real dispatch.
        _ => toast(app, &format!("cmd {}('{}', '{}')", c, a, b)),
    }
}
