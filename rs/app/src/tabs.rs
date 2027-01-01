//! Website tab management, Guard (HTTPS-only + allowlist), Shield WebView2 hooks,
//! session persistence/restore, and fullscreen (port of MainForm.cs + Protection.cs wiring).

use std::sync::{mpsc, Arc};

use webview2_com::{
    AcceleratorKeyPressedEventHandler,
    ContainsFullScreenElementChangedEventHandler,
    CreateCoreWebView2ControllerCompletedHandler,
    DOMContentLoadedEventHandler,
    DocumentTitleChangedEventHandler,
    FaviconChangedEventHandler,
    GetFaviconCompletedHandler,
    HistoryChangedEventHandler,
    IsDocumentPlayingAudioChangedEventHandler,
    IsMutedChangedEventHandler,
    LaunchingExternalUriSchemeEventHandler,
    NavigationCompletedEventHandler,
    NavigationStartingEventHandler,
    NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler,
    ProcessFailedEventHandler,
    SourceChangedEventHandler,
    WebResourceRequestedEventHandler,
    WindowCloseRequestedEventHandler,
    CoTaskMemPWSTR,
    Microsoft::Web::WebView2::Win32::*,
};
use windows::{
    core::{w, Interface, BOOL, PWSTR},
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi,
        System::Com::IStream,
        UI::Input::KeyboardAndMouse,
        UI::WindowsAndMessaging::{
            self, GWL_STYLE, WINDOWPLACEMENT, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
            WS_OVERLAPPEDWINDOW, WS_THICKFRAME,
        },
    },
};
use yozora_adblock::Kind;
use yozora_core::{nav, store::Saved};

use crate::{
    commands, defer, free_wstr, loc, push_app, push_state, set_wstr, toast, wstr, App, Fail,
    BAR_HEIGHT, R, TIMER_COUNT, TIMER_SAVE,
};

pub const MAX_TABS: usize = 32;
pub const MAX_CLOSED: usize = 12;

pub struct Tab {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub is_private: bool,
    pub pinned: bool,
    pub home: bool,
    pub loading: bool,
    pub pane: Option<HWND>,
    pub controller: Option<ICoreWebView2Controller>,
    pub core: Option<ICoreWebView2>,
    /// True while an async CreateCoreWebView2ControllerWithOptions is in flight.
    pub creating: bool,
    /// Pending URL to navigate to once async view creation completes.
    pub pending_nav: Option<String>,
    /// Pending HTML string (local image viewer) to render once async view creation completes.
    pub pending_html: Option<String>,
    /// Last http->https upgrade URL, to break redirect loops.
    pub upgraded: Option<String>,
    pub navigating: String,
    pub page_host: String,
    pub icon: String,
    pub blocked: i32,
}

impl Tab {
    pub fn new(id: i64, is_private: bool) -> Self {
        Self {
            id,
            url: String::new(),
            title: String::new(),
            is_private,
            pinned: false,
            home: true,
            loading: false,
            pane: None,
            controller: None,
            core: None,
            creating: false,
            pending_nav: None,
            pending_html: None,
            upgraded: None,
            navigating: String::new(),
            page_host: String::new(),
            icon: String::new(),
            blocked: 0,
        }
    }

    pub fn close_view(&mut self) {
        if let Some(c) = self.controller.take() {
            unsafe {
                let _ = c.Close();
            }
        }
        self.core = None;
        if let Some(pane) = self.pane.take() {
            unsafe {
                let _ = WindowsAndMessaging::DestroyWindow(pane);
            }
        }
        self.creating = false;
        self.pending_nav = None;
        self.pending_html = None;
    }

    pub fn audio(&self) -> bool {
        let Some(c) = &self.core else { return false };
        let Ok(c8) = c.cast::<ICoreWebView2_8>() else { return false };
        let mut val = BOOL(0);
        unsafe { c8.IsDocumentPlayingAudio(&mut val).is_ok() && val.as_bool() }
    }

    pub fn muted(&self) -> bool {
        let Some(c) = &self.core else { return false };
        let Ok(c8) = c.cast::<ICoreWebView2_8>() else { return false };
        let mut val = BOOL(0);
        unsafe { c8.IsMuted(&mut val).is_ok() && val.as_bool() }
    }

    pub fn set_muted(&self, muted: bool) {
        let Some(c) = &self.core else { return };
        if let Ok(c8) = c.cast::<ICoreWebView2_8>() {
            unsafe {
                let _ = c8.SetIsMuted(muted);
            }
        }
    }

    pub fn can_go_back(&self) -> bool {
        let Some(c) = &self.core else { return false };
        let mut val = BOOL(0);
        unsafe { c.CanGoBack(&mut val).is_ok() && val.as_bool() }
    }

    pub fn can_go_forward(&self) -> bool {
        let Some(c) = &self.core else { return false };
        let mut val = BOOL(0);
        unsafe { c.CanGoForward(&mut val).is_ok() && val.as_bool() }
    }
}

pub fn active_tab(app: &App) -> Option<&Tab> {
    let id = app.active_id?;
    app.tabs.iter().find(|t| t.id == id)
}

pub fn active_tab_mut(app: &mut App) -> Option<&mut Tab> {
    let id = app.active_id?;
    app.tabs.iter_mut().find(|t| t.id == id)
}

pub fn tab_by_id(app: &App, id: i64) -> Option<&Tab> {
    app.tabs.iter().find(|t| t.id == id)
}

pub fn tab_by_id_mut(app: &mut App, id: i64) -> Option<&mut Tab> {
    app.tabs.iter_mut().find(|t| t.id == id)
}

pub fn shielded(app: &App, page_host: &str) -> bool {
    let s = &app.store.data.settings;
    s.adblock && !s.allow_ads.iter().any(|h| h == page_host)
}

pub fn add_tab(app: &mut App, is_private: bool) -> i64 {
    let id = app.next_id;
    app.next_id += 1;
    app.tabs.push(Tab::new(id, is_private));
    id
}

pub fn new_tab(ptr: *mut App, is_private: bool) {
    let app = unsafe { &mut *ptr };
    if app.tabs.len() >= MAX_TABS {
        let msg = loc(app, "All 32 tabs are open.", "Alle 32 Tabs sind belegt.");
        toast(app, msg);
        return;
    }
    let id = add_tab(app, is_private);
    select_tab(ptr, id);
    let app = unsafe { &mut *ptr };
    unsafe {
        let _ = KeyboardAndMouse::SetFocus(Some(app.bar_pane));
    }
    if let Some(b) = &app.bar {
        crate::post(&b.core, &serde_json::json!({ "t": "focus" }));
    }
}

pub fn open_url(ptr: *mut App, url: Option<String>, in_new_tab: bool, is_private: bool) {
    let app = unsafe { &mut *ptr };
    let Some(url) = url.filter(|u| nav::allowed(u)) else {
        let msg = loc(
            app,
            "That address cannot be opened.",
            "Diese Adresse kann nicht geöffnet werden.",
        );
        toast(app, msg);
        return;
    };

    let target_id = if in_new_tab || app.active_id.is_none() {
        if app.tabs.len() >= MAX_TABS {
            let msg = loc(app, "All 32 tabs are open.", "Alle 32 Tabs sind belegt.");
            toast(app, msg);
            return;
        }
        let id = add_tab(app, is_private);
        app.active_id = Some(id);
        id
    } else {
        app.active_id.unwrap()
    };

    app.panel.clear();
    let image_html = local_image_viewer(&url);
    let needs_create = {
        let Some(t) = tab_by_id_mut(app, target_id) else { return };
        t.home = false;
        t.url = url.clone();
        t.upgraded = None;
        if let Some(core) = &t.core {
            if let Some(html) = &image_html {
                navigate_to_string(core, html);
            } else {
                navigate_core(core, &url);
            }
            false
        } else if t.creating {
            if let Some(html) = image_html {
                t.pending_html = Some(html);
            } else {
                t.pending_nav = Some(url.clone());
            }
            false
        } else {
            if let Some(html) = image_html {
                t.pending_html = Some(html);
            } else {
                t.pending_nav = Some(url.clone());
            }
            true
        }
    };

    if needs_create {
        if let Err(e) = create_tab_view_async(ptr, target_id, None) {
            let app = unsafe { &mut *ptr };
            toast(app, &e.0);
        }
    }
    show_active(ptr);
}

pub fn select_tab(ptr: *mut App, id: i64) {
    let app = unsafe { &mut *ptr };
    if !app.tabs.iter().any(|t| t.id == id) {
        return;
    }
    let old_id = app.active_id;
    if app.full_screen {
        set_full_screen(ptr, false);
    }
    let app = unsafe { &mut *ptr };
    app.active_id = Some(id);
    app.panel.clear();
    if old_id != Some(id) {
        if let Some(old) = old_id {
            commands::auto_mini(ptr, old, true);
        }
    }
    let lazy_url = {
        let app = unsafe { &*ptr };
        tab_by_id(app, id).and_then(|t| {
            if !t.home && t.core.is_none() && !t.creating && !t.url.is_empty() {
                Some((t.url.clone(), t.is_private))
            } else {
                None
            }
        })
    };
    if let Some((url, is_private)) = lazy_url {
        open_url(ptr, Some(url), false, is_private);
        return;
    }
    show_active(ptr);
    commands::auto_mini(ptr, id, false);
}

pub fn show_active(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    let Some(active_id) = app.active_id else { return };
    let (web, active_pane, window_title) = {
        let Some(t) = tab_by_id(app, active_id) else { return };
        let web = app.panel.is_empty() && !t.home && t.controller.is_some();
        let title = if !t.title.is_empty() && !t.home {
            format!("{} - Yozora", t.title)
        } else {
            "Yozora".to_string()
        };
        (web, t.pane, title)
    };

    unsafe {
        for x in &app.tabs {
            if let Some(pane) = x.pane {
                let show = web && x.id == active_id;
                let _ = WindowsAndMessaging::ShowWindow(
                    pane,
                    if show {
                        WindowsAndMessaging::SW_SHOW
                    } else {
                        WindowsAndMessaging::SW_HIDE
                    },
                );
                if let Some(ctrl) = &x.controller {
                    let _ = ctrl.SetIsVisible(show);
                }
            }
        }
        let _ = WindowsAndMessaging::ShowWindow(
            app.app_pane,
            if web {
                WindowsAndMessaging::SW_HIDE
            } else {
                WindowsAndMessaging::SW_SHOW
            },
        );
        if let Some(a) = &app.appw {
            let _ = a.controller.SetIsVisible(!web);
        }
        if web {
            if let Some(pane) = active_pane {
                let _ = KeyboardAndMouse::SetFocus(Some(pane));
            }
        }
        let pw = wstr(&window_title);
        set_wstr(pw, &window_title);
        let _ = WindowsAndMessaging::SetWindowTextW(app.hwnd, pw);
        free_wstr(pw);
    }

    if !web {
        push_app(app);
    }
    push_state(app);
}

pub fn show_panel(ptr: *mut App, name: &str) {
    let app = unsafe { &mut *ptr };
    app.panel = name.to_string();
    show_active(ptr);
    let app = unsafe { &mut *ptr };
    unsafe {
        let _ = KeyboardAndMouse::SetFocus(Some(app.app_pane));
    }
}

pub fn close_tab(ptr: *mut App, id: i64) {
    let app = unsafe { &mut *ptr };
    let Some(idx) = app.tabs.iter().position(|t| t.id == id) else { return };
    let mut t = app.tabs.remove(idx);
    if !t.is_private && !t.url.is_empty() && app.store.data.settings.remember_closed {
        app.closed.insert(
            0,
            Saved {
                url: t.url.clone(),
                title: t.title.clone(),
                pinned: false,
            },
        );
        if app.closed.len() > MAX_CLOSED {
            app.closed.truncate(MAX_CLOSED);
        }
    }
    t.close_view();
    if app.tabs.is_empty() {
        app.active_id = None;
        new_tab(ptr, false);
        return;
    }
    if app.active_id == Some(id) {
        app.active_id = None;
        let next_idx = idx.min(app.tabs.len() - 1);
        let next_id = app.tabs[next_idx].id;
        select_tab(ptr, next_id);
    } else {
        changed(ptr);
    }
}

pub fn cycle_tab(ptr: *mut App, step: isize) {
    let app = unsafe { &*ptr };
    if app.tabs.is_empty() {
        return;
    }
    let idx = app
        .active_id
        .and_then(|id| app.tabs.iter().position(|t| t.id == id))
        .unwrap_or(0) as isize;
    let len = app.tabs.len() as isize;
    let next = ((idx + step) % len + len) % len;
    let next_id = app.tabs[next as usize].id;
    select_tab(ptr, next_id);
}

pub fn move_tab(ptr: *mut App, from: &str, to: &str) {
    let (Ok(a), Ok(b)) = (from.parse::<i64>(), to.parse::<i64>()) else { return };
    let app = unsafe { &mut *ptr };
    let Some(from_idx) = app.tabs.iter().position(|t| t.id == a) else { return };
    let Some(to_idx) = app.tabs.iter().position(|t| t.id == b) else { return };
    if from_idx == to_idx {
        return;
    }
    let item = app.tabs.remove(from_idx);
    app.tabs.insert(to_idx, item);
    changed(ptr);
}

pub fn reopen_closed(ptr: *mut App) {
    let saved = {
        let app = unsafe { &mut *ptr };
        if app.closed.is_empty() {
            return;
        }
        app.closed.remove(0)
    };
    open_url(ptr, Some(saved.url), true, false);
}

pub fn restore_session(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    if app.store.data.settings.restore {
        let saved = app.store.data.session.clone();
        for s in saved {
            if app.tabs.len() >= MAX_TABS || !nav::allowed(&s.url) {
                continue;
            }
            let id = add_tab(app, false);
            if let Some(t) = tab_by_id_mut(app, id) {
                t.url = s.url;
                t.title = s.title;
                t.pinned = s.pinned;
                t.home = false;
            }
        }
    }
    if app.tabs.is_empty() {
        add_tab(app, false);
    }
    let first_id = app.tabs[0].id;
    select_tab(ptr, first_id);
}

pub fn persist(app: &mut App) {
    app.store.data.session.clear();
    if app.store.data.settings.restore {
        for t in &app.tabs {
            if !t.is_private && !t.url.is_empty() && !t.home {
                app.store.data.session.push(Saved {
                    url: t.url.clone(),
                    title: t.title.clone(),
                    pinned: t.pinned,
                });
            }
        }
    }
    if let Err(e) = app.store.save() {
        toast(app, &e.to_string());
    }
}

pub fn changed(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    unsafe {
        WindowsAndMessaging::SetTimer(Some(app.hwnd), TIMER_SAVE, 1500, None);
    }
    push_state(app);
}

pub fn schedule_count_update(app: &App) {
    unsafe {
        WindowsAndMessaging::SetTimer(Some(app.hwnd), TIMER_COUNT, 400, None);
    }
}

pub fn save_and_push(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    persist(app);
    push_app(app);
    push_state(app);
}

pub fn set_full_screen(ptr: *mut App, on: bool) {
    let app = unsafe { &mut *ptr };
    if on == app.full_screen {
        return;
    }
    app.full_screen = on;
    unsafe {
        if on {
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let _ = WindowsAndMessaging::GetWindowPlacement(app.hwnd, &mut wp);
            app.old_placement = Some(wp);
            let style = WindowsAndMessaging::GetWindowLongW(app.hwnd, GWL_STYLE);
            app.old_style = style as u32;
            let fs_style = style & !(WS_CAPTION.0 as i32 | WS_THICKFRAME.0 as i32);
            WindowsAndMessaging::SetWindowLongW(app.hwnd, GWL_STYLE, fs_style);
            let mon = Gdi::MonitorFromWindow(app.hwnd, Gdi::MONITOR_DEFAULTTONEAREST);
            let mut mi = Gdi::MONITORINFO {
                cbSize: std::mem::size_of::<Gdi::MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = Gdi::GetMonitorInfoW(mon, &mut mi);
            let r = mi.rcMonitor;
            let _ = WindowsAndMessaging::ShowWindow(app.bar_pane, WindowsAndMessaging::SW_HIDE);
            let _ = WindowsAndMessaging::SetWindowPos(
                app.hwnd,
                Some(WindowsAndMessaging::HWND_TOP),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                WindowsAndMessaging::SWP_FRAMECHANGED | WindowsAndMessaging::SWP_NOOWNERZORDER,
            );
        } else {
            let restore_style = if app.old_style != 0 {
                app.old_style as i32
            } else {
                WS_OVERLAPPEDWINDOW.0 as i32
            };
            WindowsAndMessaging::SetWindowLongW(app.hwnd, GWL_STYLE, restore_style);
            let _ = WindowsAndMessaging::ShowWindow(app.bar_pane, WindowsAndMessaging::SW_SHOW);
            if let Some(wp) = app.old_placement.take() {
                let _ = WindowsAndMessaging::SetWindowPlacement(app.hwnd, &wp);
            }
            let _ = WindowsAndMessaging::SetWindowPos(
                app.hwnd,
                None,
                0,
                0,
                0,
                0,
                WindowsAndMessaging::SWP_NOMOVE
                    | WindowsAndMessaging::SWP_NOSIZE
                    | WindowsAndMessaging::SWP_NOZORDER
                    | WindowsAndMessaging::SWP_FRAMECHANGED,
            );
        }
    }
    crate::layout(ptr);
}

pub fn apply_password_setting(app: &App, on: bool) {
    for t in &app.tabs {
        if !t.is_private {
            if let Some(core) = &t.core {
                if let Ok(settings) = unsafe { core.Settings() } {
                    if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
                        unsafe {
                            let _ = s4.SetIsPasswordAutosaveEnabled(on);
                        }
                    }
                }
            }
        }
    }
}

pub fn zoom(ptr: *mut App, factor: f64) {
    let app = unsafe { &mut *ptr };
    let msg = {
        let Some(t) = active_tab(app) else { return };
        if t.home {
            return;
        }
        let Some(ctrl) = &t.controller else { return };
        let mut cur = 1.0f64;
        unsafe {
            let _ = ctrl.ZoomFactor(&mut cur);
        }
        let z = if factor == 0.0 {
            1.0
        } else {
            (cur * factor).clamp(0.25, 4.0)
        };
        unsafe {
            let _ = ctrl.SetZoomFactor(z);
        }
        format!("{} %", (z * 100.0).round() as i32)
    };
    toast(app, &msg);
}

pub fn toggle_mute(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    if let Some(t) = active_tab(app) {
        if t.core.is_some() {
            let m = t.muted();
            t.set_muted(!m);
        }
    }
}

pub fn toggle_shield(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    let Some(t) = active_tab(app) else { return };
    if t.home || t.page_host.is_empty() {
        return;
    }
    let host = t.page_host.clone();
    let core = t.core.clone();
    let s = &mut app.store.data.settings;
    if !s.adblock {
        s.adblock = true;
        s.allow_ads.retain(|h| h != &host);
    } else if let Some(idx) = s.allow_ads.iter().position(|h| h == &host) {
        s.allow_ads.remove(idx);
    } else {
        s.allow_ads.push(host.clone());
    }
    let is_on = shielded(app, &host);
    let msg = loc(
        app,
        if is_on {
            "Shield on for this site."
        } else {
            "Shield off for this site."
        },
        if is_on {
            "Schutz für diese Seite an."
        } else {
            "Schutz für diese Seite aus."
        },
    )
    .to_string();
    save_and_push(ptr);
    let app = unsafe { &mut *ptr };
    toast(app, &msg);
    if let Some(c) = core {
        unsafe {
            let _ = c.Reload();
        }
    }
}

pub fn layout_tab_panes(app: &App, w: i32, h: i32, bar_h: i32) {
    let page_y = if app.full_screen { 0 } else { bar_h };
    let page_h = (h - page_y).max(0);
    let flags = WindowsAndMessaging::SWP_NOZORDER | WindowsAndMessaging::SWP_NOACTIVATE;
    unsafe {
        for t in &app.tabs {
            if let Some(pane) = t.pane {
                let _ = WindowsAndMessaging::SetWindowPos(pane, None, 0, page_y, w, page_h, flags);
            }
            if let Some(ctrl) = &t.controller {
                let _ = ctrl.SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: page_h,
                });
            }
        }
    }
}

pub fn navigate_core(core: &ICoreWebView2, url: &str) {
    unsafe {
        let pw = wstr(url);
        set_wstr(pw, url);
        let _ = core.Navigate(pw);
        free_wstr(pw);
    }
}

pub fn navigate_to_string(core: &ICoreWebView2, html: &str) {
    unsafe {
        let pw = wstr(html);
        set_wstr(pw, html);
        let _ = core.NavigateToString(pw);
        free_wstr(pw);
    }
}

/// If `url` is a local image file, return a viewer page embedding the file bytes.
/// WebView2's own file:// navigation reports "not found" for arbitrary dropped files,
/// so images are rendered from memory instead of via a file URL.
pub fn local_image_viewer(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let path = rest.strip_prefix('/')?;
    let decoded = percent_decode(path);
    let lower = decoded.to_lowercase();
    let mime = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".bmp") {
        "image/bmp"
    } else if lower.ends_with(".avif") {
        "image/avif"
    } else {
        return None;
    };
    let win_path = decoded.replace('/', r"\");
    let bytes = std::fs::read(&win_path).ok()?;
    let name = decoded.rsplit('/').next().unwrap_or("").replace('<', "&lt;").replace('>', "&gt;");
    Some(format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>body{{margin:0;background:#11111a;display:flex;flex-direction:column;align-items:center;justify-content:center;min-height:100vh;font-family:sans-serif;color:#ddd}}img{{max-width:96vw;max-height:92vh;border-radius:12px}}p{{margin:10px}}</style></head><body><p>{name}</p><img src="data:{mime};base64,{}" alt=""></body></html>"#,
        crate::commands::base64_encode(&bytes)
    ))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Create a child HWND pane + WebView2 controller asynchronously (safe inside event callbacks
/// such as NewWindowRequested, because it never pumps a nested modal loop).
pub fn create_tab_view_async(
    ptr: *mut App,
    tab_id: i64,
    new_window_args: Option<(ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2Deferral)>,
) -> R<()> {
    let app = unsafe { &mut *ptr };
    let Some(env) = app.env.clone() else {
        return Err(Fail("WebView2 environment not initialized".into()));
    };
    let (is_private, pane) = {
        let mut rc = RECT::default();
        unsafe {
            let _ = WindowsAndMessaging::GetClientRect(app.hwnd, &mut rc);
        }
        let bar_h = if app.full_screen {
            0
        } else {
            (BAR_HEIGHT * app.scale) as i32
        };
        let pane = unsafe {
            WindowsAndMessaging::CreateWindowExW(
                Default::default(),
                w!("YozoraPane"),
                w!(""),
                WS_CHILD | WS_CLIPCHILDREN,
                0,
                bar_h,
                rc.right,
                (rc.bottom - bar_h).max(0),
                Some(app.hwnd),
                None,
                None,
                None,
            )?
        };
        let Some(t) = tab_by_id_mut(app, tab_id) else {
            unsafe {
                let _ = WindowsAndMessaging::DestroyWindow(pane);
            }
            return Ok(());
        };
        t.pane = Some(pane);
        t.creating = true;
        (t.is_private, pane)
    };

    let env10: ICoreWebView2Environment10 = env.cast::<ICoreWebView2Environment10>()?;
    let opts = unsafe { env10.CreateCoreWebView2ControllerOptions()? };
    let profile_name = if is_private { "private" } else { "sites" };
    unsafe {
        let pw = wstr(profile_name);
        set_wstr(pw, profile_name);
        let r = opts.SetProfileName(pw);
        free_wstr(pw);
        r?;
        if is_private {
            opts.SetIsInPrivateModeEnabled(true)?;
        }
    }

    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |error_code, controller| {
            let result = (|| -> R<()> {
                error_code?;
                let ctrl = controller.ok_or_else(|| Fail("null WebView2 controller".into()))?;
                if unsafe { (*ptr).destroyed } {
                    unsafe {
                        let _ = ctrl.Close();
                    }
                    return Ok(());
                }
                finish_tab_view(ptr, tab_id, pane, ctrl, new_window_args.as_ref())?;
                Ok(())
            })();
            if let Some((_, deferral)) = &new_window_args {
                unsafe {
                    let _ = deferral.Complete();
                }
            }
            if let Err(e) = result {
                if !unsafe { (*ptr).destroyed } {
                    let app = unsafe { &mut *ptr };
                    toast(app, &e.0);
                    if let Some(t) = tab_by_id_mut(app, tab_id) {
                        t.creating = false;
                        t.close_view();
                    }
                }
            }
            Ok(())
        },
    ));

    unsafe {
        env10.CreateCoreWebView2ControllerWithOptions(pane, &opts, &handler)?;
    }
    Ok(())
}

/// Synchronous view creation used only by ClearData (runs outside WebView2 event callbacks).
pub fn create_temp_view_sync(app: &App, pane: HWND) -> R<(ICoreWebView2Controller, ICoreWebView2)> {
    let Some(env) = app.env.clone() else {
        return Err(Fail("WebView2 environment not initialized".into()));
    };
    let env10: ICoreWebView2Environment10 = env.cast::<ICoreWebView2Environment10>()?;
    let opts = unsafe { env10.CreateCoreWebView2ControllerOptions()? };
    unsafe {
        let pw = wstr("sites");
        set_wstr(pw, "sites");
        let r = opts.SetProfileName(pw);
        free_wstr(pw);
        r?;
    }
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env10
                .CreateCoreWebView2ControllerWithOptions(pane, &opts, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code, controller| {
            error_code?;
            let _ = tx.send(controller.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER)));
            Ok(())
        }),
    )?;
    let ctrl = rx
        .recv()
        .map_err(|_| Fail("temp controller creation failed".into()))??;
    let core = unsafe { ctrl.CoreWebView2()? };
    Ok((ctrl, core))
}

fn finish_tab_view(
    ptr: *mut App,
    tab_id: i64,
    pane: HWND,
    ctrl: ICoreWebView2Controller,
    new_window: Option<&(ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2Deferral)>,
) -> R<()> {
    let app = unsafe { &mut *ptr };
    if tab_by_id(app, tab_id).is_none() {
        unsafe {
            let _ = ctrl.Close();
            let _ = WindowsAndMessaging::DestroyWindow(pane);
        }
        return Ok(());
    }

    let core = unsafe { ctrl.CoreWebView2()? };
    let is_private = tab_by_id(app, tab_id).map(|t| t.is_private).unwrap_or(false);
    let save_passwords = app.store.data.settings.save_passwords;

    unsafe {
        // Bounds + dark default background + external drop allowed for site tabs.
        let mut rc = RECT::default();
        let _ = WindowsAndMessaging::GetClientRect(pane, &mut rc);
        let _ = ctrl.SetBounds(RECT {
            left: 0,
            top: 0,
            right: rc.right,
            bottom: rc.bottom,
        });
        if let Ok(c2) = ctrl.cast::<ICoreWebView2Controller2>() {
            let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 14,
                G: 16,
                B: 32,
            });
        }
        if let Ok(c4) = ctrl.cast::<ICoreWebView2Controller4>() {
            let _ = c4.SetAllowExternalDrop(true);
        }

        // Security hardening for untrusted website tabs.
        let settings = core.Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
            let _ = s4.SetIsPasswordAutosaveEnabled(!is_private && save_passwords);
            let _ = s4.SetIsGeneralAutofillEnabled(false);
        }
        if let Ok(c13) = core.cast::<ICoreWebView2_13>() {
            if let Ok(profile) = c13.Profile() {
                if let Ok(p3) = profile.cast::<ICoreWebView2Profile3>() {
                    let _ = p3.SetPreferredTrackingPreventionLevel(
                        COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
                    );
                }
            }
        }

        // Keyboard shortcuts on every site webview.
        let mut tok = 0;
        ctrl.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    commands::on_key(ptr, &args);
                }
                Ok(())
            })),
            &mut tok,
        )?;
    }

    wire_site_events(ptr, tab_id, &core)?;

    let (pending_nav, pending_html) = {
        let app = unsafe { &mut *ptr };
        let Some(t) = tab_by_id_mut(app, tab_id) else {
            unsafe {
                let _ = ctrl.Close();
                let _ = WindowsAndMessaging::DestroyWindow(pane);
            }
            return Ok(());
        };
        t.controller = Some(ctrl);
        t.core = Some(core.clone());
        t.creating = false;
        (t.pending_nav.take(), t.pending_html.take())
    };

    if let Some((args, _)) = new_window {
        unsafe {
            let _ = args.SetNewWindow(&core);
        }
        select_tab(ptr, tab_id);
    } else if let Some(html) = pending_html {
        navigate_to_string(&core, &html);
    } else if let Some(url) = pending_nav {
        navigate_core(&core, &url);
    }

    show_active(ptr);
    Ok(())
}

fn wire_site_events(ptr: *mut App, tab_id: i64, core: &ICoreWebView2) -> R<()> {
    unsafe {
        // Permissions denied.
        let mut tok = 0;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_sender, args| {
                if let Some(args) = args {
                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // Guard (NavigationStarting).
        let mut tok = 0;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    guard(ptr, tab_id, &args);
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // Block external URI schemes (mailto:, ms-settings:, etc.).
        if let Ok(c18) = core.cast::<ICoreWebView2_18>() {
            let mut tok = 0;
            c18.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_sender, args| {
                    if let Some(args) = args {
                        let _ = args.SetCancel(true);
                        if !(*ptr).destroyed {
                            let app = &mut *ptr;
                            let msg = loc(
                                app,
                                "Links that open other programs are blocked.",
                                "Links, die andere Programme starten, sind blockiert.",
                            );
                            toast(app, msg);
                        }
                    }
                    Ok(())
                })),
                &mut tok,
            )?;
        }

        // SourceChanged.
        let mut tok = 0;
        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _args| {
                if (*ptr).destroyed {
                    return Ok(());
                }
                if let Some(c) = sender {
                    let mut uri = PWSTR(std::ptr::null_mut());
                    if c.Source(&mut uri).is_ok() {
                        let s = CoTaskMemPWSTR::from(uri).to_string();
                        if s.starts_with("http") {
                            if let Some(t) = tab_by_id_mut(&mut *ptr, tab_id) {
                                t.url = s;
                            }
                            changed(ptr);
                        }
                    }
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // DocumentTitleChanged.
        let mut tok = 0;
        core.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(move |sender, _args| {
                if (*ptr).destroyed {
                    return Ok(());
                }
                if let Some(c) = sender {
                    let mut title = PWSTR(std::ptr::null_mut());
                    if c.DocumentTitle(&mut title).is_ok() {
                        let s = CoTaskMemPWSTR::from(title).to_string();
                        if let Some(t) = tab_by_id_mut(&mut *ptr, tab_id) {
                            t.title = s;
                        }
                        changed(ptr);
                    }
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // HistoryChanged.
        let mut tok = 0;
        core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_sender, _args| {
                if !(*ptr).destroyed {
                    push_state(&mut *ptr);
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // NavigationCompleted.
        let mut tok = 0;
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                if (*ptr).destroyed {
                    return Ok(());
                }
                let ok = args
                    .and_then(|a| {
                        let mut b = BOOL(0);
                        a.IsSuccess(&mut b).ok().map(|_| b.as_bool())
                    })
                    .unwrap_or(false);
                let mut visit_info = None;
                let app = &mut *ptr;
                if let Some(t) = tab_by_id_mut(app, tab_id) {
                    t.loading = false;
                    if ok {
                        t.upgraded = None;
                        if !t.is_private {
                            if let Some(c) = sender {
                                let mut sp = PWSTR(std::ptr::null_mut());
                                let mut tp = PWSTR(std::ptr::null_mut());
                                let src = if c.Source(&mut sp).is_ok() {
                                    CoTaskMemPWSTR::from(sp).to_string()
                                } else {
                                    String::new()
                                };
                                let ttl = if c.DocumentTitle(&mut tp).is_ok() {
                                    CoTaskMemPWSTR::from(tp).to_string()
                                } else {
                                    String::new()
                                };
                                visit_info = Some((src, ttl));
                            }
                        }
                    }
                }
                if let Some((src, ttl)) = visit_info {
                    app.store.visit(&src, &ttl);
                }
                changed(ptr);
                Ok(())
            })),
            &mut tok,
        )?;

        // Audio / mute state.
        if let Ok(c8) = core.cast::<ICoreWebView2_8>() {
            let mut tok = 0;
            c8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |_s, _a| {
                    if !(*ptr).destroyed {
                        push_state(&mut *ptr);
                    }
                    Ok(())
                })),
                &mut tok,
            )?;
            let mut tok = 0;
            c8.add_IsMutedChanged(
                &IsMutedChangedEventHandler::create(Box::new(move |_s, _a| {
                    if !(*ptr).destroyed {
                        push_state(&mut *ptr);
                    }
                    Ok(())
                })),
                &mut tok,
            )?;
        }

        // NewWindowRequested with deferral (user-initiated, < MAX_TABS, allowed URL).
        let mut tok = 0;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_sender, args| {
                let Some(args) = args else { return Ok(()) };
                let _ = args.SetHandled(true);
                if (*ptr).destroyed {
                    return Ok(());
                }
                // Night fix (m01364): the child inherits its parent's privacy, so all
                // three logs below gate on the PARENT tab's is_private.
                let is_private = tab_by_id(&*ptr, tab_id)
                    .map(|t| t.is_private)
                    .unwrap_or(false);
                let mut ui = BOOL(0);
                let user_init = args.IsUserInitiated(&mut ui).is_ok() && ui.as_bool();
                if !user_init || (*ptr).tabs.len() >= MAX_TABS {
                    let uri = _nwr_uri(&args);
                    ad_log_priv(
                        &(*ptr).store.folder,
                        &format!("POPUP-IGNORED(not user-initiated or full) {uri}"),
                        is_private,
                    );
                    return Ok(());
                }
                let mut up = PWSTR(std::ptr::null_mut());
                let uri = if args.Uri(&mut up).is_ok() {
                    CoTaskMemPWSTR::from(up).to_string()
                } else {
                    String::new()
                };
                if !nav::allowed(&uri) && uri != "about:blank" {
                    ad_log_priv(
                        &(*ptr).store.folder,
                        &format!("POPUP-BLOCKED(scheme) {uri}"),
                        is_private,
                    );
                    return Ok(());
                }
                let Ok(deferral) = args.GetDeferral() else { return Ok(()) };
                ad_log_priv(
                    &(*ptr).store.folder,
                    &format!("POPUP-TAB {uri}"),
                    is_private,
                );
                let child_id = add_tab(&mut *ptr, is_private);
                if let Some(child) = tab_by_id_mut(&mut *ptr, child_id) {
                    child.url = uri;
                    child.home = false;
                }
                if let Err(e) = create_tab_view_async(ptr, child_id, Some((args, deferral.clone()))) {
                    let _ = deferral.Complete();
                    let app = &mut *ptr;
                    toast(app, &e.0);
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // WindowCloseRequested -> defer close_tab.
        let mut tok = 0;
        core.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_sender, _args| {
                if !(*ptr).destroyed {
                    defer(ptr, move || close_tab(ptr, tab_id));
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // Fullscreen toggle.
        let mut tok = 0;
        core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _args| {
                if (*ptr).destroyed {
                    return Ok(());
                }
                if (*ptr).active_id == Some(tab_id) {
                    if let Some(c) = sender {
                        let mut fs = BOOL(0);
                        if c.ContainsFullScreenElement(&mut fs).is_ok() {
                            set_full_screen(ptr, fs.as_bool());
                        }
                    }
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // ProcessFailed.
        let mut tok = 0;
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_sender, _args| {
                if !(*ptr).destroyed {
                    let app = &mut *ptr;
                    let msg = loc(
                        app,
                        "The page process stopped. Reload the tab.",
                        "Der Seitenprozess wurde beendet. Lade den Tab neu.",
                    );
                    toast(app, msg);
                }
                Ok(())
            })),
            &mut tok,
        )?;

        // Shield wiring (adblock network 403s + cosmetic CSS + YouTube skip + favicon).
        wire_shield(ptr, tab_id, core)?;
    }
    Ok(())
}

/// URI of a NewWindowRequested event, for the debug log (empty string on failure).
unsafe fn _nwr_uri(args: &ICoreWebView2NewWindowRequestedEventArgs) -> String {
    let mut up = PWSTR(std::ptr::null_mut());
    if args.Uri(&mut up).is_ok() {
        CoTaskMemPWSTR::from(up).to_string()
    } else {
        String::new()
    }
}

/// TODO task 1: adblock decision log for debug builds only -> <profile>/adblock-debug.log.
/// Release builds return immediately (call sites are block/document paths, so the
/// format! cost never lands in release). Night fix (m01364): private tabs must never
/// leak addresses into the log — every call site passes the tab's own `is_private`
/// flag (for NewWindowRequested: the parent tab's, since the child inherits its privacy).
fn ad_log_priv(folder: &std::path::Path, line: &str, is_private: bool) {
    if !cfg!(debug_assertions) || is_private {
        return;
    }
    use std::io::Write;
    let ts = yozora_core::store::now();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("adblock-debug.log"))
    {
        let _ = writeln!(f, "{ts} {line}");
    }
}

unsafe fn guard(ptr: *mut App, tab_id: i64, args: &ICoreWebView2NavigationStartingEventArgs) {
    if (*ptr).destroyed {
        return;
    }
    let mut up = PWSTR(std::ptr::null_mut());
    if args.Uri(&mut up).is_err() {
        return;
    }
    let uri = CoTaskMemPWSTR::from(up).to_string();
    if uri == "about:blank" {
        return;
    }
    // Night fix (m01364): private-tab gate for every ad_log in this function.
    let is_private = tab_by_id(&*ptr, tab_id)
        .map(|t| t.is_private)
        .unwrap_or(false);
    if !nav::allowed(&uri) {
        ad_log_priv(
            &(*ptr).store.folder,
            &format!("NAV-BLOCKED(scheme) {uri}"),
            is_private,
        );
        let _ = args.SetCancel(true);
        return;
    }
    let app = &mut *ptr;
    if app.store.data.settings.https_only && nav::is_plain_http(&uri) {
        let _ = args.SetCancel(true);
        let secure = nav::to_https(&uri);
        let should_upgrade = tab_by_id(app, tab_id)
            .map(|t| t.upgraded.as_deref() != Some(secure.as_str()))
            .unwrap_or(false);
        if should_upgrade {
            if let Some(t) = tab_by_id_mut(app, tab_id) {
                t.upgraded = Some(secure.clone());
            }
            defer(ptr, move || {
                if let Some(t) = tab_by_id(&*ptr, tab_id) {
                    if let Some(core) = &t.core {
                        navigate_core(core, &secure);
                    }
                }
            });
        } else {
            app.blocked_url = secure;
            defer(ptr, move || {
                if (*ptr).active_id == Some(tab_id) {
                    show_panel(ptr, "blocked");
                }
            });
        }
        return;
    }
    // TODO task 1: top-level ad redirects die here too. NavigationStarting fires
    // before WebResourceRequested and updates t.navigating, so the Document request
    // then matches the "page you asked for" skip in wire_shield and slips through.
    // Checking at navigation start with the PREVIOUS page's host catches script/meta
    // redirects (window.location, meta refresh) before the ad document loads.
    if let Some(blocker) = app.blocker.as_ref().map(Arc::clone) {
        let prev_host = tab_by_id(app, tab_id)
            .map(|t| t.page_host.clone())
            .unwrap_or_default();
        // Night fix (m01364): should_block_navigation is deliberately narrow — whole-host
        // rules only, another site only, never without a previous page. Path/pattern
        // rules and typed addresses can no longer cancel a normal page load.
        if shielded(app, &prev_host) && blocker.should_block_navigation(&uri, &prev_host) {
            ad_log_priv(
                &app.store.folder,
                &format!("NAV-BLOCKED(ad redirect) {uri} (from {prev_host})"),
                is_private,
            );
            let _ = args.SetCancel(true);
            return;
        }
    }
    let mut redir = BOOL(0);
    let is_redirect = args.IsRedirected(&mut redir).is_ok() && redir.as_bool();
    let host = extract_host(&uri);
    if let Some(t) = tab_by_id_mut(app, tab_id) {
        t.loading = true;
        t.navigating = uri;
        t.page_host = host;
        if !is_redirect {
            t.blocked = 0;
            t.icon.clear();
        }
    }
    push_state(app);
}

fn kind_for(c: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> Kind {
    match c {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => Kind::SCRIPT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => Kind::IMAGE,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => Kind::STYLE,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => Kind::XHR,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => Kind::FRAME,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => Kind::FONT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => Kind::MEDIA,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => Kind::SOCKET,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => Kind::PING,
        _ => Kind::OTHER,
    }
}

/// Best-effort YouTube ad skip script (matches Protection.cs).
const YOUTUBE_SKIP_JS: &str = "if(!window.__yz){window.__yz=1;let was=false,muted=false;setInterval(()=>{\
const p=document.querySelector('.html5-video-player'),v=p&&p.querySelector('video');if(!v)return;\
const ad=p.classList.contains('ad-showing');if(ad){if(!was){muted=v.muted;was=true}v.muted=true;\
if(isFinite(v.duration))v.currentTime=v.duration;\
const s=document.querySelector('.ytp-skip-ad-button,.ytp-ad-skip-button,.ytp-ad-skip-button-modern');if(s)s.click()}\
else if(was){v.muted=muted;was=false}},400)}";

unsafe fn wire_shield(ptr: *mut App, tab_id: i64, core: &ICoreWebView2) -> R<()> {
    core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
    let mut tok = 0;
    core.add_WebResourceRequested(
        &WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else { return Ok(()) };
            if (*ptr).destroyed {
                return Ok(());
            }
            let app = &mut *ptr;
            let Some(blocker) = app.blocker.as_ref().map(Arc::clone) else { return Ok(()) };
            // Night fix (m01364): private tabs must never leak addresses into the log.
            let (navigating, page_host, is_private) = {
                let Some(t) = tab_by_id(app, tab_id) else { return Ok(()) };
                (t.navigating.clone(), t.page_host.clone(), t.is_private)
            };
            if !shielded(app, &page_host) {
                return Ok(());
            }
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER;
            let _ = args.ResourceContext(&mut ctx);
            let Ok(req) = args.Request() else { return Ok(()) };
            let mut up = PWSTR(std::ptr::null_mut());
            if req.Uri(&mut up).is_err() {
                return Ok(());
            }
            let uri = CoTaskMemPWSTR::from(up).to_string();
            // Never block the top-level document the user asked for.
            if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && uri == navigating {
                ad_log_priv(
                    &app.store.folder,
                    &format!("ALLOW-DOC(top-level) {uri} page={page_host}"),
                    is_private,
                );
                return Ok(());
            }
            if !blocker.should_block(&uri, &page_host, kind_for(ctx)) {
                if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                    ad_log_priv(
                        &app.store.folder,
                        &format!("ALLOW-DOC {uri} page={page_host}"),
                        is_private,
                    );
                }
                return Ok(());
            }
            if let Some(env) = &app.env {
                if let Ok(resp) = env.CreateWebResourceResponse(
                    Option::<&IStream>::None,
                    403,
                    w!("Blocked"),
                    w!(""),
                ) {
                    ad_log_priv(
                        &app.store.folder,
                        &format!("BLOCK <{uri}> page={page_host} ctx={ctx:?}"),
                        is_private,
                    );
                    let _ = args.SetResponse(&resp);
                    if let Some(t) = tab_by_id_mut(app, tab_id) {
                        t.blocked += 1;
                    }
                    schedule_count_update(app);
                }
            }
            Ok(())
        })),
        &mut tok,
    )?;

    // DOMContentLoaded -> cosmetic CSS + YouTube ad skip (ICoreWebView2_2).
    if let Ok(c2) = core.cast::<ICoreWebView2_2>() {
        let mut tok = 0;
        c2.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(move |sender, _args| {
                if (*ptr).destroyed {
                    return Ok(());
                }
                let Some(c) = sender else { return Ok(()) };
                let app = &*ptr;
                let Some(blocker) = app.blocker.as_ref().map(Arc::clone) else { return Ok(()) };
                let page_host = tab_by_id(app, tab_id)
                    .map(|t| t.page_host.clone())
                    .unwrap_or_default();
                if !shielded(app, &page_host) {
                    return Ok(());
                }
                let css = blocker.css(&page_host);
                if !css.is_empty() {
                    let encoded = serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".into());
                    let js = format!(
                        "(t=>{{const s=new CSSStyleSheet();s.replaceSync(t);\
document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}})({encoded})"
                    );
                    execute_script(&c, &js);
                }
                if page_host == "youtube.com" || page_host.ends_with(".youtube.com") {
                    execute_script(&c, YOUTUBE_SKIP_JS);
                }
                Ok(())
            })),
            &mut tok,
        )?;
    }

    // FaviconChanged -> base64 PNG data URL (< 100 KB).
    if let Ok(c15) = core.cast::<ICoreWebView2_15>() {
        let mut tok = 0;
        c15.add_FaviconChanged(
            &FaviconChangedEventHandler::create(Box::new(move |sender, _args| {
                if (*ptr).destroyed {
                    return Ok(());
                }
                let Some(c) = sender else { return Ok(()) };
                let Ok(c15) = c.cast::<ICoreWebView2_15>() else { return Ok(()) };
                let handler = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
                    if hr.is_err() || (*ptr).destroyed {
                        return Ok(());
                    }
                    // C# Protection.cs: icon = 0 < len < 100000 ? dataURL : "".
                    let bytes = match &stream {
                        Some(s) => read_stream_capped(s, 100_000),
                        None => None,
                    };
                    if let Some(t) = tab_by_id_mut(&mut *ptr, tab_id) {
                        t.icon = match &bytes {
                            Some(b) if !b.is_empty() && b.len() < 100_000 => format!(
                                "data:image/png;base64,{}",
                                commands::base64_encode(b)
                            ),
                            // Empty stream or oversized icon: clear it like C#.
                            _ => String::new(),
                        };
                    }
                    push_state(&mut *ptr);
                    Ok(())
                }));
                let _ = c15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler);
                Ok(())
            })),
            &mut tok,
        )?;
    }

    Ok(())
}

pub fn execute_script(core: &ICoreWebView2, js: &str) {
    unsafe {
        let pw = wstr(js);
        set_wstr(pw, js);
        let _ = core.ExecuteScript(pw, Option::<&ICoreWebView2ExecuteScriptCompletedHandler>::None);
        free_wstr(pw);
    }
}

fn extract_host(uri: &str) -> String {
    let Some((_, rest)) = uri.split_once("://") else {
        return String::new();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(ipv6) = host_port.strip_prefix('[') {
        return ipv6
            .split(']')
            .next()
            .map(|s| format!("[{s}]"))
            .unwrap_or_default()
            .to_lowercase();
    }
    host_port
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase()
}

fn read_stream_capped(stream: &IStream, cap: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let mut read = 0u32;
        let hr = unsafe { stream.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut read)) };
        if hr.is_err() || read == 0 {
            break;
        }
        if out.len() + read as usize >= cap {
            return None;
        }
        out.extend_from_slice(&buf[..read as usize]);
    }
    Some(out)
}
