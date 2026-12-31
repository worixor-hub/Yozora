//! Yozora Windows host.
//!
//! Port of Program.cs + MainForm.cs:
//!   * single-threaded App state in a Box off GWLP_USERDATA, plain GetMessage loop
//!   * one shared WebView2 environment on <profile>/Web
//!   * bar + app internal webviews (profile "interface", virtual-host mappings DenyCors)
//!   * website tabs managed in tabs.rs; command dispatch & shortcuts in commands.rs
//!   * Qwen Code's modules (filters.rs, import_bridge.rs, platform.rs) hook into the
//!     thin adapter functions at the bottom of this file once committed.

#![windows_subsystem = "windows"]

#[macro_use]
extern crate webview2_com_macros;

mod commands;
mod extensions;
mod tabs;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{mpsc, Arc},
};

use serde_json::Value;
use webview2_com::{
    AcceleratorKeyPressedEventHandler,
    CoTaskMemPWSTR,
    CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::*,
    NavigationStartingEventHandler,
    NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler,
    WebMessageReceivedEventHandler,
};
use windows::{
    core::{w, Interface, PWSTR},
    Win32::{
        Foundation::{
            ERROR_ALREADY_EXISTS, E_POINTER, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
        },
        Graphics::{Dwm::DwmSetWindowAttribute, Gdi},
        System::{Com, Com::*, LibraryLoader, Threading},
        UI::{
            HiDpi,
            Input::KeyboardAndMouse,
            WindowsAndMessaging::{
                self, MF_BYCOMMAND, MF_SEPARATOR, MINMAXINFO, MSG, WINDOWPLACEMENT, WNDCLASSW,
            },
        },
    },
};
use yozora_adblock::Blocker;
use yozora_core::store::{Saved, Store};

pub const WM_YOZORA: u32 = WindowsAndMessaging::WM_APP + 1;
pub const TIMER_SAVE: usize = 1;
pub const TIMER_COUNT: usize = 2;
pub const BAR_HEIGHT: f32 = 90.0; // C# MainForm.BarHeight

// Host->JS string marshalling: PWSTR from CoTaskMemAlloc, freed after the call.
pub fn wstr(s: &str) -> windows::core::PWSTR {
    unsafe { windows::core::PWSTR::from_raw(Com::CoTaskMemAlloc((s.len() + 1) * 2).cast()) }
}

pub unsafe fn set_wstr(pwstr: windows::core::PWSTR, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        std::ptr::copy_nonoverlapping(units.as_ptr(), pwstr.0.cast::<u16>(), units.len());
        *pwstr.as_ptr().add(units.len()) = 0;
    }
}

pub unsafe fn free_wstr(pwstr: windows::core::PWSTR) {
    Com::CoTaskMemFree(Some(pwstr.0.cast()));
}

// ---------- error plumbing ----------

#[derive(Debug)]
pub struct Fail(pub String);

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
pub type R<T> = std::result::Result<T, Fail>;

// ---------- webview2-com-macros host contract ----------
// `#[completed_callback]` expands code that refers to `crate::Result`,
// `crate::Error::WindowsError` and `crate::wait_with_pump`, and its
// `wait_for_async_operation` returns `crate::Result<()>` whose error is
// the *channel* error — so the alias must be webview2_com's own.
pub type Result<T> = webview2_com::Result<T>;
pub use webview2_com::{Error, wait_with_pump};

// ---------- app state ----------

pub struct Internal {
    #[allow(dead_code)]
    pub controller: ICoreWebView2Controller,
    pub core: ICoreWebView2,
}

pub struct App {
    pub hwnd: HWND,
    pub bar_pane: HWND,
    pub app_pane: HWND,
    pub scale: f32,
    chrome_w: i32,
    chrome_h: i32,
    pub thread_id: u32,
    pub store: Store,
    pub profile_dir: PathBuf,
    pub exe_dir: PathBuf,
    /// Night task 2: filter-list search roots, in order (see filter_roots).
    pub filter_dirs: Vec<PathBuf>,
    pub ui_folder: String,
    pub media_folder: String,
    pub env: Option<ICoreWebView2Environment>,
    pub bar: Option<Internal>,
    pub appw: Option<Internal>,
    /// Night task 12: hidden "sites" controller whose only job is to hand us
    /// the profile handle for extension management.
    pub ext_ctl: Option<Internal>,
    pub tabs: Vec<tabs::Tab>,
    pub closed: Vec<Saved>,
    pub active_id: Option<i64>,
    pub next_id: i64,
    pub panel: String,
    pub blocked_url: String,
    pub bar_ready: bool,
    pub app_ready: bool,
    pub destroyed: bool,
    pub full_screen: bool,
    pub suggest_items: Vec<(String, String)>,
    /// Generation of the latest suggestion request; stale async results are dropped.
    pub suggest_gen: u64,
    pub suggest_query: String,
    pub suggest_tab: Option<i64>,
    pub old_placement: Option<WINDOWPLACEMENT>,
    pub old_style: u32,
    pub blocker: Option<Arc<Blocker>>,
    pub updating: bool,
    pub importing: bool,
    pub import_result: String,
    /// Decrypted imported passwords, kept in memory only (never written to disk).
    pub imported_passwords: Vec<yozora_importer::PasswordEntry>,
    /// Commands deferred out of WebView2 event callbacks (C# BeginInvoke).
    pub queue: VecDeque<Box<dyn FnOnce()>>,
}

pub fn loc<'a>(app: &App, en: &'a str, de: &'a str) -> &'a str {
    if app.store.data.settings.lang == "de" {
        de
    } else {
        en
    }
}

/// Cross-thread variant of `defer`: only the raw pointer value and a closure cross
/// to this function; both are used on the UI thread — the closure runs in the message
/// loop (where App is touched freely), and (*ptr).thread_id is read here just to post
/// WM_YOZORA. Same contract as every other defer() caller that passes `move |...| {...}`
/// capturing ptr from a WebView2 event callback.
pub unsafe fn defer_raw(ptr: *mut App, f: impl FnOnce() + 'static) {
    if (*ptr).destroyed {
        return;
    }
    (*ptr).queue.push_back(Box::new(f));
    let _ = WindowsAndMessaging::PostThreadMessageW(
        (*ptr).thread_id,
        WM_YOZORA,
        WPARAM::default(),
        LPARAM::default(),
    );
}

pub fn defer(ptr: *mut App, f: impl FnOnce() + 'static) {
    unsafe {
        if (*ptr).destroyed {
            return;
        }
        (*ptr).queue.push_back(Box::new(f));
        let _ = WindowsAndMessaging::PostThreadMessageW(
            (*ptr).thread_id,
            WM_YOZORA,
            WPARAM::default(),
            LPARAM::default(),
        );
    }
}

// ---------- filter lists (port of Protection.cs LoadFilters) ----------

/// C# Protection.cs Lists — the three EasyList files, in load order.
pub const FILTER_LISTS: [&str; 3] = ["easylist.txt", "easyprivacy.txt", "easylist-germany.txt"];

/// C# Protection.cs ListUrls — download URLs for FILTER_LISTS, same order (night task 5).
pub const LIST_URLS: [&str; 3] = [
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
    "https://easylist.to/easylistgermany/easylistgermany.txt",
];

/// C# Commands.cs RunKey — HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
/// Kept as UTF-16 literals because windows-rs 0.62's w! macro only accepts literals.
pub const RUN_KEY: &[u16] = &[
    0x0053, 0x006F, 0x0066, 0x0074, 0x0077, 0x0061, 0x0072, 0x0065, // "Software"
    0x005C,                                                          // '\'
    0x004D, 0x0069, 0x0063, 0x0072, 0x006F, 0x0073, 0x006F, 0x0066,
    0x0074, // "Microsoft"
    0x005C,
    0x0057, 0x0069, 0x006E, 0x0064, 0x006F, 0x0077, 0x0073, // "Windows"
    0x005C,
    0x0043, 0x0075, 0x0072, 0x0072, 0x0065, 0x006E, 0x0074, // "Current"
    0x0056, 0x0065, 0x0072, 0x0073, 0x0069, 0x006F, 0x006E, // "Version"
    0x005C,
    0x0052, 0x0075, 0x006E, // "Run"
    0x0000,
];

/// Window/taskbar icon: logo.ico from the ui folder, else next to the exe.
/// (Night task 10: original night-sky logo, drawn in rs/app/ui/logo.svg and
/// rasterized by rs/app/assets/make_logo.js into a multi-size .ico.)
fn set_window_icon(hwnd: HWND, ui_folder: &PathBuf, exe_dir: &PathBuf) {
    let path = [ui_folder.clone(), exe_dir.join("ui"), exe_dir.clone()]
        .into_iter()
        .map(|d| d.join("logo.ico"))
        .find(|p| p.exists());
    let Some(path) = path else { return };
    let wide: Vec<u16> = path
        .display()
        .to_string()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // Load explicit sizes (ICON_SMALL=16, ICON_BIG=32) and keep the handles:
    // destroying them right after WM_SETICON left the title bar/taskbar blank.
    for (wparam, size) in [(WPARAM(0), 16i32), (WPARAM(1), 32i32)] {
        let img = unsafe {
            WindowsAndMessaging::LoadImageW(
                None,
                windows::core::PCWSTR::from_raw(wide.as_ptr()),
                WindowsAndMessaging::IMAGE_ICON,
                size,
                size,
                WindowsAndMessaging::LR_LOADFROMFILE,
            )
        };
        if let Ok(h) = img {
            unsafe {
                let _ = WindowsAndMessaging::SendMessageW(
                    hwnd,
                    WindowsAndMessaging::WM_SETICON,
                    Some(wparam),
                    Some(LPARAM(h.0 as isize)),
                );
            }
        }
    }
}

/// C# FilterFile: <profile>/Filters/<name> if it exists, else exe_dir/filters/<name>.
pub fn filter_file(app: &App, name: &str) -> PathBuf {
    let updated = app.store.folder.join("Filters").join(name);
    if updated.exists() {
        return updated;
    }
    // Night task 2: a clean build may run from rs/target/debug without a filters/ folder
    // next to the exe. Search the same roots as ui_folder (manifest dir) and the project
    // layout above target/, then fall back to the C# location.
    for root in &app.filter_dirs {
        let p = root.join("filters").join(name);
        if p.exists() {
            return p;
        }
    }
    app.exe_dir.join("filters").join(name)
}

/// Night task 2: candidate folders that may contain filters/. First the exe dir (C#),
/// then CARGO_MANIFEST_DIR of yozora-app (= rs/app, so .. = project root) and its parent.
pub fn filter_dirs(exe_dir: &PathBuf) -> Vec<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // Night fix (m01364): the repo ships filters in <project root>/source/filters, not
    // in a bare filters/ folder. A clean build must find them without a manual copy.
    let project_root = manifest.join("..").join("..");
    vec![
        exe_dir.clone(),
        project_root.clone(),
        project_root.join("source"),
        manifest,
    ]
}

/// C# LoadFilters on a worker thread; the result is delivered back through defer()
/// because App lives on the UI thread. Blocker::load skips files that don't exist.
pub fn load_filters_async(ptr: *mut App) {
    let paths: Vec<PathBuf> = unsafe { FILTER_LISTS.iter().map(|n| filter_file(&*ptr, n)).collect() };
    // Night task 2: warn when a list is missing from every search root (C# LoadFilters
    // silently skips missing files via Blocker.Load; the user asked for an explicit warning).
    let missing: Vec<String> = FILTER_LISTS
        .iter()
        .zip(&paths)
        .filter(|(_, p)| !p.exists())
        .map(|(name, _)| name.to_string())
        .collect();
    // The pointer crosses the thread boundary but is only ever dereferenced on
    // the UI thread (C# Task.Run(() => Blocker.Load) + PushApp back on the form).
    let raw = ptr as usize; // Send wrapper; cast back inside defer_raw's caller.
    std::thread::spawn(move || {
        let result = yozora_adblock::Blocker::load(paths).map(Arc::new);
        unsafe {
            let ptr = raw as *mut App;
            defer_raw(ptr, move || match result {
                Ok(blocker) => {
                    if blocker.rules == 0 && !missing.is_empty() {
                        toast(
                            &*ptr,
                            &format!("No filter lists found. Missing: {}. Copy them into a filters/ folder next to the app.", missing.join(", ")),
                        );
                    } else if let Some(first) = missing.first() {
                        toast(&*ptr, &format!("Filter list not found: {first}"));
                    }
                    (*ptr).blocker = Some(blocker);
                    commands::push_app(&*ptr);
                }
                Err(e) => toast(&*ptr, &format!("Ad blocker lists could not be loaded: {e}")),
            });
        }
    });
}

pub fn post(core: &ICoreWebView2, value: &Value) {
    let text = value.to_string();
    unsafe {
        let pw = wstr(&text);
        set_wstr(pw, &text);
        let _ = core.PostWebMessageAsJson(pw);
        free_wstr(pw);
    }
}

pub fn toast(app: &App, text: &str) {
    if app.bar_ready {
        if let Some(b) = &app.bar {
            post(&b.core, &serde_json::json!({ "t": "toast", "text": text }));
        }
    }
}

pub fn push_state(app: &App) {
    commands::push_state(app);
}

pub fn push_app(app: &App) {
    commands::push_app(app);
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
        && unsafe { windows::Win32::Foundation::GetLastError() }.0 == ERROR_ALREADY_EXISTS.0
    {
        unsafe {
            let text = wstr("Yozora is already running.");
            set_wstr(text, "Yozora is already running.");
            WindowsAndMessaging::MessageBoxW(None, text, w!("Yozora"), WindowsAndMessaging::MB_OK);
            free_wstr(text);
        }
        return;
    }

    // C# Program.cs: CoreWebView2Environment.GetAvailableBrowserVersionString() —
    // a clean message when the Edge WebView2 Runtime is missing.
    if let Err(e) = check_webview2_runtime() {
        unsafe {
            let text = format!(
                "The Microsoft Edge WebView2 Runtime could not be loaded.\n\
                 Install it from https://developer.microsoft.com/microsoft-edge/webview2/\n\n{}",
                e
            );
            let pw = wstr(&text);
            set_wstr(pw, &text);
            WindowsAndMessaging::MessageBoxW(None, pw, w!("Yozora"), WindowsAndMessaging::MB_OK);
            free_wstr(pw);
        }
        return;
    }

    if let Err(e) = run() {
        unsafe {
            let text = format!("Yozora could not start:\n{}", e.0);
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

/// C# Program.cs try { CoreWebView2Environment.GetAvailableBrowserVersionString(); }.
/// webview2-com only re-exports the COM interfaces, so this goes through its
/// transitive webview2-com-sys binding (static link against WebView2Loader).
fn check_webview2_runtime() -> std::result::Result<(), String> {
    use webview2_com_sys::Microsoft::Web::WebView2::Win32::*;
    unsafe {
        let mut version: windows::core::PWSTR = windows::core::PWSTR(std::ptr::null_mut());
        GetAvailableCoreWebView2BrowserVersionString(
            Option::<&windows::core::PCWSTR>::None,
            &mut version,
        )
        .map_err(|e| e.to_string())?;
        if !version.0.is_null() {
            free_wstr(version);
        }
        Ok(())
    }
}

fn run() -> R<()> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let profile_dir = PathBuf::from(local).join("Yozora");
    let store = Store::open(&profile_dir)?;
    let web_folder = profile_dir.join("Web");
    let media_folder = profile_dir.join("Wallpapers");
    std::fs::create_dir_all(&web_folder)?;
    std::fs::create_dir_all(&media_folder)?;

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_default();
    let exe_ui = exe_dir.join("ui");
    let manifest_ui = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui");
    let candidates = [exe_ui, manifest_ui];
    let ui_folder = candidates
        .iter()
        .find(|d| d.join("bar.html").exists())
        .ok_or_else(|| Fail("ui/ folder not found next to the executable".into()))?;

    let dpi = unsafe { HiDpi::GetDpiForSystem() };
    let scale = dpi as f32 / 96.0;

    let ptr = unsafe {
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

        set_window_icon(hwnd, &ui_folder, &exe_dir);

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

        let mut wr = RECT::default();
        let mut cr = RECT::default();
        let _ = WindowsAndMessaging::GetWindowRect(hwnd, &mut wr);
        let _ = WindowsAndMessaging::GetClientRect(hwnd, &mut cr);

        let bar_pane = WindowsAndMessaging::CreateWindowExW(
            Default::default(),
            w!("YozoraPane"),
            w!(""),
            WindowsAndMessaging::WS_CHILD
                | WindowsAndMessaging::WS_VISIBLE
                | WindowsAndMessaging::WS_CLIPCHILDREN,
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
            WindowsAndMessaging::WS_CHILD
                | WindowsAndMessaging::WS_VISIBLE
                | WindowsAndMessaging::WS_CLIPCHILDREN,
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
            profile_dir,
            filter_dirs: filter_dirs(&exe_dir),
            exe_dir,
            ui_folder: ui_folder.display().to_string(),
            media_folder: media_folder.display().to_string(),
            env: None,
            bar: None,
            appw: None,
            ext_ctl: None,
            tabs: Vec::new(),
            closed: Vec::new(),
            active_id: None,
            next_id: 1,
            panel: String::new(),
            blocked_url: String::new(),
            bar_ready: false,
            app_ready: false,
            destroyed: false,
            full_screen: false,
            suggest_items: Vec::new(),
            suggest_gen: 0,
            suggest_query: String::new(),
            suggest_tab: None,
            old_placement: None,
            old_style: 0,
            blocker: None,
            updating: false,
            importing: false,
            import_result: String::new(),
            imported_passwords: Vec::new(),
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
        let _ = KeyboardAndMouse::SetFocus(Some(app_pane));
        ptr
    };

    // Shared WebView2 environment on <profile>/Web.
    let env = create_environment(&web_folder.display().to_string())?;
    unsafe { (*ptr).env = Some(env.clone()) };

    // Internal webviews: bar then app, profile "interface".
    for &(pane_sel, file) in &[(0u8, "bar.html"), (1, "app.html")] {
        let pane = unsafe {
            if pane_sel == 0 {
                (*ptr).bar_pane
            } else {
                (*ptr).app_pane
            }
        };
        let internal = create_controller(&env, pane, Some("interface"), false)?;
        init_internal(ptr, &internal, file)?;
        unsafe {
            if pane_sel == 0 {
                (*ptr).bar = Some(internal);
            } else {
                (*ptr).appw = Some(internal);
            }
        }
    }

    // Restore session (or open a single fresh home tab).
    tabs::restore_session(ptr);

    // C# MainForm.Load calls LoadFilters() before InitInternal; here the window is
    // already up, so kick it off after restore — same background-load semantics.
    load_filters_async(ptr);

    // Message loop: drain deferred commands on WM_YOZORA, else GetMessage.
    let mut msg = MSG::default();
    let res = loop {
        let mut ran = false;
        while !unsafe { (*ptr).destroyed } {
            let Some(f) = (unsafe { (*ptr).queue.pop_front() }) else {
                break;
            };
            f();
            ran = true;
        }
        if unsafe { (*ptr).destroyed } {
            break Ok(());
        }
        if ran {
            continue;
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
    unsafe { drop(Box::from_raw(ptr)) };
    res
}

fn gdi_dwm_attr(n: i32) -> windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE {
    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(n)
}

// ---------- window / panes ----------

pub fn layout(ptr: *mut App) {
    unsafe {
        let app = &*ptr;
        let mut rc = RECT::default();
        let _ = WindowsAndMessaging::GetClientRect(app.hwnd, &mut rc);
        // While suggestion rows are shown, grow the bar pane so the dropdown
        // floats *over* the page (page stays at the base height) instead of
        // pushing it down. Bring the bar to the front so it covers the page.
        let extra = if !app.suggest_items.is_empty() && !app.full_screen {
            // One row is ~34px tall plus card padding; grow by the real count
            // (up to 10), not a capped 6, or the last rows get clipped.
            (app.suggest_items.len() * 36 + 16) as i32
        } else { 0 };
        let base_h = (BAR_HEIGHT * app.scale) as i32;
        let bar_h = base_h + extra;
        let flags = WindowsAndMessaging::SWP_NOZORDER | WindowsAndMessaging::SWP_NOACTIVATE;
        if !app.full_screen {
            let _ = WindowsAndMessaging::SetWindowPos(
                app.bar_pane,
                if extra > 0 { Some(WindowsAndMessaging::HWND_TOP) } else { None },
                0, 0, rc.right, bar_h,
                if extra > 0 { WindowsAndMessaging::SWP_NOACTIVATE } else { flags },
            );
            if let Some(b) = &app.bar {
                let _ = b.controller.SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: rc.right,
                    bottom: bar_h,
                });
                // Transparent while the dropdown floats over the page, so the
                // screen stays visible on both sides of the card; opaque otherwise.
                if let Ok(c2) = b.controller.cast::<ICoreWebView2Controller2>() {
                    let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                        A: if extra > 0 { 0 } else { 255 },
                        R: 14, G: 16, B: 32,
                    });
                }
            }
        }
        let page_y = if app.full_screen { 0 } else { base_h };
        let page_h = (rc.bottom - page_y).max(0);
        let _ = WindowsAndMessaging::SetWindowPos(
            app.app_pane,
            None,
            0,
            page_y,
            rc.right,
            page_h,
            flags,
        );
        if let Some(a) = &app.appw {
            let _ = a.controller.SetBounds(RECT {
                left: 0,
                top: 0,
                right: rc.right,
                bottom: page_h,
            });
        }
        tabs::layout_tab_panes(app, rc.right, rc.bottom, base_h);
    }
}

extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WindowsAndMessaging::WM_SIZE | WindowsAndMessaging::WM_GETMINMAXINFO => {
                let data = WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    WindowsAndMessaging::GWLP_USERDATA,
                );
                if data == 0 {
                    return WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp);
                }
                let ptr = data as *mut App;
                if msg == WindowsAndMessaging::WM_SIZE {
                    layout(ptr);
                    // AutoMini on minimize / restore (MainForm.cs Resize handler).
                    if let Some(active_id) = (*ptr).active_id {
                        let minimized = wp.0 == WindowsAndMessaging::SIZE_MINIMIZED as usize;
                        commands::auto_mini(ptr, active_id, minimized);
                    }
                } else {
                    let app = &*(data as *const App);
                    let mmi = &mut *(lp.0 as *mut MINMAXINFO);
                    let s = app.scale;
                    mmi.ptMinTrackSize = POINT {
                        x: (640.0 * s) as i32 + app.chrome_w,
                        y: (420.0 * s) as i32 + app.chrome_h,
                    };
                }
                WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp)
            }
            WindowsAndMessaging::WM_TIMER => {
                let data = WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    WindowsAndMessaging::GWLP_USERDATA,
                );
                if data != 0 {
                    let app = &mut *(data as *mut App);
                    match wp.0 {
                        TIMER_SAVE => {
                            let _ = WindowsAndMessaging::KillTimer(Some(hwnd), TIMER_SAVE);
                            tabs::persist(app);
                        }
                        TIMER_COUNT => {
                            let _ = WindowsAndMessaging::KillTimer(Some(hwnd), TIMER_COUNT);
                            push_state(app);
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WindowsAndMessaging::WM_CLOSE => {
                let data = WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    WindowsAndMessaging::GWLP_USERDATA,
                );
                if data != 0 {
                    tabs::persist(&mut *(data as *mut App));
                }
                let _ = WindowsAndMessaging::DestroyWindow(hwnd);
                LRESULT(0)
            }
            WindowsAndMessaging::WM_DESTROY => {
                let data = WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    WindowsAndMessaging::GWLP_USERDATA,
                );
                if data != 0 {
                    WindowsAndMessaging::SetWindowLongPtrW(
                        hwnd,
                        WindowsAndMessaging::GWLP_USERDATA,
                        0,
                    );
                    let app = &mut *(data as *mut App);
                    app.destroyed = true;
                    app.queue.clear();
                    for mut t in app.tabs.drain(..) {
                        t.close_view();
                    }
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

extern "system" fn pane_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp) }
}

// ---------- WebView2 creation ----------

fn create_environment(folder: &str) -> R<ICoreWebView2Environment> {
    let (tx, rx) = mpsc::channel();
    let folder_owned = String::from(folder);
    // Night task 12: browser extensions (Bitwarden & friends) are only
    // available when this is set at environment creation time.
    let opts = webview2_com::CoreWebView2EnvironmentOptions::default();
    unsafe { opts.set_are_browser_extensions_enabled(true) };
    // The factory wants the interface type, not the plain struct.
    let opts: ICoreWebView2EnvironmentOptions = opts.into();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            let pw = wstr(&folder_owned);
            set_wstr(pw, &folder_owned);
            let r = CreateCoreWebView2EnvironmentWithOptions(
                Option::<&windows::core::PCWSTR>::None,
                pw,
                Some(&opts),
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
            env10
                .CreateCoreWebView2ControllerWithOptions(pane, &opts, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code, controller| {
            error_code?;
            tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                .expect("send over mpsc channel");
            Ok(())
        }),
    )?;
    let controller = rx
        .recv()
        .map_err(|_| Fail("controller creation: send error".into()))??;

    unsafe {
        let mut rc = RECT::default();
        let _ = WindowsAndMessaging::GetClientRect(pane, &mut rc);
        controller.SetBounds(RECT {
            left: 0,
            top: 0,
            right: rc.right,
            bottom: rc.bottom,
        })?;
        if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
            let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 14,
                G: 16,
                B: 32,
            });
        }
        if let Ok(c4) = controller.cast::<ICoreWebView2Controller4>() {
            // Allow dropping files onto the bar/home views so JS can open
            // them as file:// links (see the drop handlers in bar.js/app.js).
            let _ = c4.SetAllowExternalDrop(true);
        }
        controller.SetIsVisible(true)?;
    }
    let core = unsafe { controller.CoreWebView2()? };
    Ok(Internal { controller, core })
}

// ---------- internal (trusted) page setup ----------

fn init_internal(ptr: *mut App, internal: &Internal, file: &str) -> R<()> {
    let from_bar = file == "bar.html";
    let core = &internal.core;
    let ctrl = &internal.controller;
    let (ui_folder, media_folder) =
        unsafe { ((*ptr).ui_folder.clone(), (*ptr).media_folder.clone()) };
    let home = format!("https://{}/", yozora_core::nav::INTERNAL_HOST);

    unsafe {
        let internal_host = wstr(yozora_core::nav::INTERNAL_HOST);
        set_wstr(internal_host, yozora_core::nav::INTERNAL_HOST);
        let media_host = wstr(yozora_core::nav::MEDIA_HOST);
        set_wstr(media_host, yozora_core::nav::MEDIA_HOST);
        let ui_path = wstr(&ui_folder);
        set_wstr(ui_path, &ui_folder);
        let media_path = wstr(&media_folder);
        set_wstr(media_path, &media_folder);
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
        r1?;
        r2?;

        let settings = core.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;

        let mut token = 0;
        ctrl.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    commands::on_key(ptr, &args);
                }
                Ok(())
            })),
            &mut token,
        )?;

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

        let mut token = 0;
        let home_src = home.clone();
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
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
                        let (c, a, b) = parse_message(&text);
                        defer(ptr, move || {
                            commands::command(ptr, from_bar, c, a, b);
                        });
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        let url = format!("{home}{file}");
        let pw = wstr(&url);
        set_wstr(pw, &url);
        let _ = core.Navigate(pw);
        free_wstr(pw);
    }
    Ok(())
}

// ---------- bridge: JS -> host ----------

fn str_field(v: &Value, key: &str) -> String {
    match v.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn parse_message(text: &str) -> (String, String, String) {
    match serde_json::from_str::<Value>(text) {
        Ok(v) if v.is_object() => (str_field(&v, "c"), str_field(&v, "a"), str_field(&v, "b")),
        _ => (String::new(), String::new(), String::new()),
    }
}

// ---------- thin hooks for Qwen Code's modules (wired once Qwen commits them) ----------

/// C# Protection.cs Sources(): Import.Find(LocalAppData, ApplicationData).
pub fn browser_sources() -> Vec<yozora_importer::Source> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let roaming = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    yozora_importer::find(PathBuf::from(local).as_path(), PathBuf::from(roaming).as_path())
}

pub fn import_source_names() -> Vec<String> {
    browser_sources().iter().map(|s| s.name.clone()).collect()
}

/// C# Commands.cs StartupEnabled(): HKCU Run key has a "Yozora" value.
pub fn platform_startup_enabled() -> bool {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            windows::core::PCWSTR(RUN_KEY.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return false;
        }
        // Any value type counts (C# GetValue("Yozora") != null).
        let exists = RegQueryValueExW(key, w!("Yozora"), None, None, None, None).is_ok();
        let _ = RegCloseKey(key);
        exists
    }
}

pub fn platform_confirm_yes_no(hwnd: HWND, text: &str) -> bool {
    unsafe {
        let pw = wstr(text);
        set_wstr(pw, text);
        let res = WindowsAndMessaging::MessageBoxW(
            Some(hwnd),
            pw,
            w!("Yozora"),
            WindowsAndMessaging::MB_YESNO | WindowsAndMessaging::MB_ICONQUESTION,
        );
        free_wstr(pw);
        res == WindowsAndMessaging::IDYES
    }
}

// ---------- native menus (night task 4, C# Commands.cs TabMenu/MainMenu) ----------

/// Track a context menu at the cursor and dispatch by command id.
/// Owner window = the top-level frame so the menu is not clipped by child panes.
pub fn track_menu(ptr: *mut App, items: &[(u32, String)], run: impl FnOnce(*mut App, u32)) {
    unsafe {
        let app = &*ptr;
        let owner = WindowsAndMessaging::GetAncestor(app.hwnd, WindowsAndMessaging::GA_ROOT);
        let menu = match WindowsAndMessaging::CreatePopupMenu() {
            Ok(m) => m,
            Err(_) => return,
        };
        for (id, text) in items {
            if *id == 0 {
                // separator
                let _ = WindowsAndMessaging::AppendMenuW(
                    menu,
                    MF_SEPARATOR,
                    0,
                    windows::core::PCWSTR(std::ptr::null()),
                );
            } else {
                let wide = wstr(text);
                set_wstr(wide, text);
                let _ = WindowsAndMessaging::AppendMenuW(
                    menu,
                    MF_BYCOMMAND,
                    *id as usize,
                    windows::core::PCWSTR(wide.0),
                );
                free_wstr(wide);
            }
        }
        let mut pt = POINT { x: 0, y: 0 };
        if WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() {
            // C# m.Show(Cursor.Position): the menu must see foreground messages.
            let _ = WindowsAndMessaging::SetForegroundWindow(owner);
            let cmd = WindowsAndMessaging::TrackPopupMenu(
                menu,
                WindowsAndMessaging::TPM_RETURNCMD | WindowsAndMessaging::TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                None,
                owner,
                None,
            );
            if cmd.as_bool() && cmd.0 != 0 {
                // BOOL from TrackPopupMenu with TPM_RETURNCMD is the command id.
                run(ptr, cmd.0 as u32);
            }
        }
        let _ = WindowsAndMessaging::DestroyMenu(menu);
    }
}

/// C# Commands.cs TabMenu(Tab t): pin/unpin, duplicate, mute, close, close others.
pub fn on_tab_menu(ptr: *mut App, tab_id: i64) {
    let (items, has_core) = {
        let app = unsafe { &*ptr };
        let Some(t) = tabs::tab_by_id(app, tab_id) else { return };
        let mut items: Vec<(u32, String)> = vec![
            (
                1,
                loc(
                    app,
                    if t.pinned { "Unpin" } else { "Pin" },
                    if t.pinned { "Lösen" } else { "Anheften" },
                )
                .into(),
            ),
        ];
        let dup = !t.home && !t.url.is_empty();
        if dup {
            items.push((2, loc(app, "Duplicate", "Duplizieren").into()));
        }
        if t.core.is_some() {
            items.push((
                3,
                loc(
                    app,
                    if t.muted() { "Unmute" } else { "Mute" },
                    if t.muted() { "Stummschalten aufheben" } else { "Stumm schalten" },
                )
                .into(),
            ));
        }
        items.push((0, String::new())); // separator
        items.push((4, loc(app, "Close", "Schließen").into()));
        let others = app.tabs.iter().any(|x| x.id != tab_id && !x.pinned);
        if others {
            items.push((5, loc(app, "Close other tabs", "Andere Tabs schließen").into()));
        }
        (items, t.core.is_some())
    };

    track_menu(ptr, &items, move |ptr, cmd| match cmd {
        1 => {
            if let Some(t) = tabs::tab_by_id_mut(unsafe { &mut *ptr }, tab_id) {
                t.pinned = !t.pinned;
            }
            tabs::changed(ptr);
        }
        2 => {
            let (url, is_private) = match tabs::tab_by_id(unsafe { &*ptr }, tab_id) {
                Some(t) => (t.url.clone(), t.is_private),
                None => return,
            };
            tabs::open_url(ptr, Some(url), true, is_private);
        }
        3 if has_core => {
            let muted = match tabs::tab_by_id(unsafe { &*ptr }, tab_id) {
                Some(t) => t.muted(),
                None => return,
            };
            if let Some(t) = tabs::tab_by_id_mut(unsafe { &mut *ptr }, tab_id) {
                t.set_muted(!muted);
            }
        }
        4 => tabs::close_tab(ptr, tab_id),
        5 => {
            // C# foreach (Tab x in Tabs.ToList()) — snapshot first: close_tab mutates.
            let others: Vec<i64> = {
                let app = unsafe { &*ptr };
                app.tabs
                    .iter()
                    .filter(|x| x.id != tab_id && !x.pinned)
                    .map(|x| x.id)
                    .collect()
            };
            for id in others {
                tabs::close_tab(ptr, id);
            }
        }
        _ => {}
    });
}

/// C# Commands.cs MainMenu() + Features.FeatureMenu(): Win32 context menu.
pub fn on_main_menu(ptr: *mut App) {
    let items: Vec<(u32, String)> = vec![
        (
            1,
            loc(unsafe { &*ptr }, "New tab\tCtrl+T", "Neuer Tab\tStrg+T").into(),
        ),
        (
            2,
            loc(
                unsafe { &*ptr },
                "New private tab\tCtrl+Shift+N",
                "Neuer privater Tab\tStrg+Umschalt+N",
            )
            .into(),
        ),
        (
            3,
            loc(
                unsafe { &*ptr },
                "Reopen closed tab\tCtrl+Shift+T",
                "Geschlossenen Tab wieder öffnen\tStrg+Umschalt+T",
            )
            .into(),
        ),
        (0, String::new()),
        (
            4,
            loc(unsafe { &*ptr }, "Bookmarks", "Lesezeichen").into(),
        ),
        (
            5,
            loc(unsafe { &*ptr }, "History", "Verlauf").into(),
        ),
        (
            6,
            loc(
                unsafe { &*ptr },
                "Import from another browser",
                "Aus anderem Browser importieren",
            )
            .into(),
        ),
        (0, String::new()),
        (
            7,
            loc(unsafe { &*ptr }, "Reading list", "Leseliste").into(),
        ),
        (
            8,
            loc(
                unsafe { &*ptr },
                "Save page for later\tCtrl+Shift+B",
                "Seite für später speichern\tStrg+Umschalt+B",
            )
            .into(),
        ),
        (
            9,
            loc(unsafe { &*ptr }, "Tab groups", "Tab-Gruppen").into(),
        ),
        (
            10,
            loc(unsafe { &*ptr }, "Notes", "Notizen").into(),
        ),
        (
            11,
            loc(unsafe { &*ptr }, "Mini player", "Mini-Player").into(),
        ),
        (0, String::new()),
        (
            12,
            loc(unsafe { &*ptr }, "Settings", "Einstellungen").into(),
        ),
    ];

    track_menu(ptr, &items, move |ptr, cmd| {
        unsafe {
            match cmd {
                1 => tabs::new_tab(ptr, false),
                2 => tabs::new_tab(ptr, true),
                3 => tabs::reopen_closed(ptr),
                // C# ShowPanel(name); the import panel also clears import_result.
                4 => tabs::show_panel(ptr, "bookmarks"),
                5 => tabs::show_panel(ptr, "history"),
                6 => {
                    (*ptr).import_result.clear();
                    tabs::show_panel(ptr, "import");
                }
                7 => tabs::show_panel(ptr, "reading"),
                9 => tabs::show_panel(ptr, "groups"),
                10 => tabs::show_panel(ptr, "notes"),
                // C# Mini(active, false) — non-quiet so the toast fires when no video plays.
                11 => {
                    let id = (*ptr).active_id.unwrap_or(0);
                    commands::mini(ptr, id, false);
                }
                12 => tabs::show_panel(ptr, "settings"),
                _ => {}
            }
        }
    });
}

/// C# Commands.cs PickWallpaper: file dialog -> copy into <profile>/Wallpapers as
/// custom-<now><ext>, delete older custom-* files, set wallpaper="custom", save+push.
/// Pick a password-export CSV (Chrome/Brave format), parse it, keep entries
/// in memory only — same policy as the browser import.
pub fn on_pick_password_file(ptr: *mut App) {
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OPENFILENAMEW,
    };
    unsafe {
        let filter: Vec<u16> = "Password CSV\0*.csv\0\0".encode_utf16().collect();
        let mut file_buf = [0u16; 32768];
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: (*ptr).hwnd,
            hInstance: HINSTANCE::default(),
            lpstrFilter: windows::core::PCWSTR(filter.as_ptr()),
            lpstrCustomFilter: windows::core::PWSTR::null(),
            nMaxCustFilter: 0,
            nFilterIndex: 1,
            lpstrFile: windows::core::PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrFileTitle: windows::core::PWSTR::null(),
            nMaxFileTitle: 0,
            lpstrInitialDir: windows::core::PCWSTR::null(),
            lpstrTitle: windows::core::PCWSTR::null(),
            Flags: OFN_EXPLORER | OFN_HIDEREADONLY | OFN_FILEMUSTEXIST,
            nFileOffset: 0,
            nFileExtension: 0,
            lpstrDefExt: windows::core::PCWSTR::null(),
            lCustData: LPARAM::default(),
            lpfnHook: None,
            lpTemplateName: windows::core::PCWSTR::null(),
            pvReserved: std::ptr::null_mut(),
            dwReserved: 0,
            FlagsEx: Default::default(),
        };
        if !GetOpenFileNameW(&mut ofn).as_bool() { return; }
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let picked = String::from_utf16_lossy(&file_buf[..end]);
        if picked.is_empty() { return; }
        match std::fs::read_to_string(&picked) {
            Ok(text) => {
                let entries = yozora_importer::parse_password_csv(&text);
                (*ptr).imported_passwords = entries;
                (*ptr).import_result = format!(
                    "{} {}",
                    (*ptr).imported_passwords.len(),
                    loc(&*ptr, "passwords read from file (shown only, never saved).", "Passwörter aus Datei gelesen (nur angezeigt, nie gespeichert)."),
                );
                commands::push_app(&*ptr);
            }
            Err(e) => toast(&*ptr, &e.to_string()),
        }
    }
}

pub fn on_pick_wallpaper(ptr: *mut App) {
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OPENFILENAMEW,
    };
    unsafe {
        let hwnd = (*ptr).hwnd;
        // C# Filter "Image or video|*.png;..." — WinForms turns '|' into NUL pairs.
        let filter: Vec<u16> = "Image or video\0*.png;*.jpg;*.jpeg;*.webp;*.gif;*.mp4;*.webm\0\0"
            .encode_utf16()
            .collect();
        // Long-path safe (C# OpenFileDialog accepts > MAX_PATH).
        let mut file_buf = [0u16; 32768];
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            hInstance: HINSTANCE::default(),
            lpstrFilter: windows::core::PCWSTR(filter.as_ptr()),
            lpstrCustomFilter: windows::core::PWSTR::null(),
            nMaxCustFilter: 0,
            nFilterIndex: 1,
            lpstrFile: windows::core::PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrFileTitle: windows::core::PWSTR::null(),
            nMaxFileTitle: 0,
            lpstrInitialDir: windows::core::PCWSTR::null(),
            lpstrTitle: windows::core::PCWSTR::null(),
            Flags: OFN_EXPLORER | OFN_HIDEREADONLY | OFN_FILEMUSTEXIST,
            nFileOffset: 0,
            nFileExtension: 0,
            lpstrDefExt: windows::core::PCWSTR::null(),
            lCustData: LPARAM::default(),
            lpfnHook: None,
            lpTemplateName: windows::core::PCWSTR::null(),
            pvReserved: std::ptr::null_mut(),
            dwReserved: 0,
            FlagsEx: Default::default(),
        };
        if !GetOpenFileNameW(&mut ofn).as_bool() {
            return; // cancelled
        }
        let picked = {
            let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            String::from_utf16_lossy(&file_buf[..end])
        };
        if picked.is_empty() {
            return;
        }
        // C#: extension whitelist, then silently ignore anything else.
        let ext = PathBuf::from(&picked)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        if ![".png", ".jpg", ".jpeg", ".webp", ".gif", ".mp4", ".webm"].contains(&ext.as_str()) {
            return;
        }
        // C#: 300 MB cap with a toast.
        let size = std::fs::metadata(&picked).map(|m| m.len()).unwrap_or(0);
        if size > 300 * 1024 * 1024 {
            toast(
                &*ptr,
                loc(&*ptr, "Files up to 300 MB only.", "Nur Dateien bis 300 MB."),
            );
            return;
        }
        // C#: unique name so a previously shown video is never locked or cached.
        let name = format!("custom-{}{}", yozora_core::store::now(), ext);
        let media = PathBuf::from((*ptr).media_folder.as_str());
        if let Err(e) = std::fs::copy(&picked, media.join(&name)) {
            toast(&*ptr, &e.to_string());
            return;
        }
        // C#: delete every other custom-* file (ignore locked ones).
        if let Ok(entries) = std::fs::read_dir(&media) {
            for old in entries.flatten() {
                let keep = old.file_name() == name.as_str();
                let is_custom = old
                    .file_name()
                    .to_string_lossy()
                    .starts_with("custom-");
                if is_custom && !keep {
                    let _ = std::fs::remove_file(old.path());
                }
            }
        }
        (*ptr).store.data.settings.custom_file = name;
        (*ptr).store.data.settings.wallpaper = "custom".into();
        tabs::save_and_push(ptr);
    }
}


/// C# Protection.cs RunImport(name, what): find the source by name (the page only
/// sends a list name, never a path), read bookmarks/history on a worker thread,
/// merge into store.Data, report counts. Night task 3.
pub fn on_run_import(ptr: *mut App, name: String, what: String) {
    unsafe {
        let app = &*ptr;
        if app.importing {
            return;
        }
        let Some(source) = browser_sources().into_iter().find(|s| s.name == name) else {
            return;
        };
        (*ptr).importing = true;
        (*ptr).import_result.clear();
        commands::push_app(&*ptr);

        // Read the source browser on a worker thread (C# Task.Run(Import.Read)).
        let raw = ptr as usize; // dereferenced again only on the UI thread inside defer_raw.
        std::thread::spawn(move || {
            let marks = what.contains("bookmarks");
            let hist = what.contains("history");
            let eng = what.contains("searchengine");
            let hp = what.contains("homepage");
            let pws = what.contains("passwords");
            let mut r = yozora_importer::read_opts(&source, marks, hist, eng, hp, pws);
            let passwords = std::mem::take(&mut r.passwords);
            let errors = std::mem::take(&mut r.errors);
            let engine = r.engine.take();
            let homepage = r.homepage.take();
            // unsafe block: the outer `unsafe` fn body already covers this scope.
            {
                let ptr = raw as *mut App;
                defer_raw(ptr, move || {
                    let app = &mut *ptr;
                    if (*ptr).destroyed {
                        return;
                    }
                    (*ptr).imported_passwords = passwords;
                    let (b, h) = yozora_importer::merge(&mut app.store.data, r);
                    let mut result = format!(
                        "{}: {}{} and {}{}",
                        source.name,
                        b,
                        loc(app, " bookmarks", " Lesezeichen"),
                        h,
                        loc(app, " history entries added.", " Verlaufseinträge hinzugefügt."),
                    );
                    // Night task 7: apply the per-source switches the page sent.
                    if let Some(engine) = engine {
                        app.store.data.settings.engine = engine.clone();
                        result.push_str(&format!(" {}", loc(app, "Search engine:", "Suchmaschine:")));
                        result.push(' ');
                        result.push_str(&engine);
                        result.push('.');
                    }
                    if let Some(hp) = homepage {
                        app.store.data.settings.homepage = hp.clone();
                        result.push_str(&format!(" {}", loc(app, "Homepage:", "Startseite:")));
                        result.push(' ');
                        result.push_str(&hp);
                        result.push('.');
                    }
                    if !errors.is_empty() {
                        result.push(' ');
                        result.push_str(loc(app, "Problem: ", "Problem: "));
                        for e in &errors {
                            result.push_str(e);
                            result.push(' ');
                        }
                        result.push_str(loc(
                            app,
                            "Close that browser completely and try again.",
                            "Schließe den Browser vollständig und versuche es erneut.",
                        ));
                    }
                    (*ptr).import_result = result;
                    (*ptr).importing = false;
                    tabs::save_and_push(ptr);
                });
            }
        });
    }
}

/// C# Protection.cs UpdateFilters — only runs when the settings button is pressed.
/// Downloads each list to <profile>/Filters/<name>.new with a 60 s cap, validates it
/// (first line starts with "[Adblock", size >= 20000), moves it into place, reloads.
/// Real search-engine autocomplete: DuckDuckGo JSON first, Google suggest
/// fallback. Returns plain suggestion strings (empty on any failure).
pub fn fetch_suggestions(q: &str) -> Vec<String> {
    let enc = q.replace(' ', "+");
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(3))
        .build();
    if let Ok(resp) = agent.get(&format!("https://duckduckgo.com/ac/?q={enc}")).call() {
        if let Ok(v) = resp.into_string() {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&v) {
                if let Some(arr) = parsed.as_array() {
                    let out: Vec<String> = arr.iter().filter_map(|e| e.get("phrase").and_then(|p| p.as_str())).map(|s| s.to_string()).collect();
                    if !out.is_empty() { return out; }
                }
            }
        }
    }
    if let Ok(resp) = agent.get(&format!("https://suggestqueries.google.com/ac?q={enc}&client=firefox&json=1")).call() {
        if let Ok(v) = resp.into_string() {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&v) {
                if let Some(list) = parsed.as_array().and_then(|a| a.get(1)).and_then(|s| s.as_array()) {
                    return list.iter().filter_map(|e| e.as_str()).map(|s| s.to_string()).collect();
                }
            }
        }
    }
    Vec::new()
}

pub fn on_update_filters(ptr: *mut App) {
    unsafe {
        if (*ptr).updating {
            return;
        }
        (*ptr).updating = true;
        commands::push_app(&*ptr);
        let dir = (*ptr).store.folder.join("Filters");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            (*ptr).updating = false;
            toast(&*ptr, &e.to_string());
            return;
        }
        // The pointer crosses the thread boundary but is only dereferenced on the UI
        // thread inside defer_raw (same contract as load_filters_async / RunImport).
        let raw = ptr as usize;
        std::thread::spawn(move || {
            let outcome: std::result::Result<(), String> = (|| {
                use std::io::Read;
                // C#: Task.Delay(60000) cap -> ureq total request timeout.
                let agent = ureq::AgentBuilder::new()
                    .timeout(std::time::Duration::from_secs(60))
                    .build();
                for (name, url) in FILTER_LISTS.iter().zip(LIST_URLS.iter()) {
                    // ureq 2.x: Response IS the reader (no body_mut in this version).
                    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
                    let mut bytes = Vec::new();
                    // ureq 2.x: into_reader() is the boxed body reader.
                    let mut reader = resp.into_reader();
                    reader
                        .read_to_end(&mut bytes)
                        .map_err(|e| e.to_string())?;
                    // C# validation: first line starts with "[Adblock" and >= 20000 bytes.
                    if bytes.len() < 20_000 {
                        return Err("That was not a filter list.".into());
                    }
                    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
                    let first = head.lines().next().unwrap_or("");
                    if !first.starts_with("[Adblock") {
                        return Err("That was not a filter list.".into());
                    }
                    let tmp = dir.join(format!("{name}.new"));
                    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
                    let final_path = dir.join(name);
                    if final_path.exists() {
                        let _ = std::fs::remove_file(&final_path);
                    }
                    std::fs::rename(&tmp, &final_path).map_err(|e| e.to_string())?;
                }
                Ok(())
            })();
            defer_raw(raw as *mut App, move || {
                let ptr = raw as *mut App;
                if (*ptr).destroyed {
                    return;
                }
                (*ptr).updating = false;
                match outcome {
                    Ok(()) => {
                        toast(
                            &*ptr,
                            loc(&*ptr, "Filter lists updated.", "Filterlisten aktualisiert."),
                        );
                        load_filters_async(ptr);
                    }
                    Err(e) => {
                        // C#: Toast("Update failed: " + e.Message).
                        let msg = format!(
                            "{}{e}",
                            loc(&*ptr, "Update failed: ", "Aktualisierung fehlgeschlagen: ")
                        );
                        toast(&*ptr, &msg);
                    }
                }
                commands::push_app(&*ptr);
            });
        });
    }
}

/// C# Commands.cs SetStartup(bool): write/delete the "Yozora" value in HKCU Run.
#[allow(unused_variables)] // ptr reserved for a future toast; parity call site passes it.
pub fn on_set_startup(ptr: *mut App, on: bool) {
    use windows::Win32::System::Registry::*;
    unsafe {
        let exe = std::env::current_exe().unwrap_or_default();
        // C#: k.SetValue("Yozora", "\"" + Application.ExecutablePath + "\"")
        // C#: k.SetValue("Yozora", "\"" + Application.ExecutablePath + "\"")
        let units: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().collect();
        let mut key = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            windows::core::PCWSTR(RUN_KEY.as_ptr()),
            None,
            windows::core::PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .is_err()
        {
            return;
        }
        if on {
            // NUL-terminated UTF-16 like C# Registry.SetValue("...") for a string.
            let mut with_nul = units.clone();
            with_nul.push(0);
            let data: Vec<u8> = with_nul.iter().flat_map(|u| u.to_le_bytes()).collect();
            let _ = RegSetValueExW(key, w!("Yozora"), None, REG_SZ, Some(&data));
        } else {
            // C#: DeleteValue("Yozora", throwOnMissing: false).
            let _ = RegDeleteValueW(key, w!("Yozora"));
        }
        let _ = RegCloseKey(key);
    }
}
