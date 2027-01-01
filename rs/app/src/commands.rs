//! State pushes, JS->host command dispatch, feature commands, PiP, ClearData,
//! and keyboard shortcuts (port of Commands.cs + Features.cs).

use std::collections::HashSet;

use serde_json::{json, Value};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, ClearBrowsingDataCompletedHandler,
    Microsoft::Web::WebView2::Win32::*,
};
use windows::{
    core::{Interface, PWSTR},
    Win32::UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT},
        WindowsAndMessaging,
    },
};
use yozora_core::{
    nav,
    store::{Group, Link, Store},
};

use crate::{defer, extensions, free_wstr, loc, post, set_wstr, tabs, toast, wstr, App};

// ---------- host -> JS state ----------

pub fn tab_list(app: &App) -> Vec<Value> {
    app.tabs
        .iter()
        .map(|t| {
            let title = if t.home {
                ""
            } else if !t.title.is_empty() {
                &t.title
            } else {
                &t.url
            };
            json!({
                "id": t.id,
                "title": title,
                "url": if t.home { "" } else { &t.url },
                "isPrivate": t.is_private,
                "pinned": t.pinned,
                "loading": t.loading,
                "icon": if t.home { "" } else { &t.icon },
                "audio": t.audio(),
                "muted": t.muted(),
            })
        })
        .collect()
}

pub fn push_state(app: &App) {
    let Some(b) = app.bar.as_ref() else { return };
    if !app.bar_ready {
        return;
    }
    let Some(t) = tabs::active_tab(app) else { return };
    let web = !t.home && app.panel.is_empty();
    let d = &app.store.data;

    let suggestions: Vec<&Link> = if t.is_private {
        Vec::new()
    } else {
        let mut seen = HashSet::new();
        d.bookmarks
            .iter()
            .chain(d.history.iter().take(150))
            .filter(|l| seen.insert(l.url.as_str()))
            .take(300)
            .collect()
    };

    let can_back = !app.panel.is_empty() || (t.core.is_some() && (t.home || t.can_go_back()));
    let can_forward = web && t.core.is_some() && t.can_go_forward();
    let bookmarked = d.bookmarks.iter().any(|x| x.url == t.url);

    post(
        &b.core,
        &json!({
            "t": "state",
            "lang": d.settings.lang,
            "accent": d.settings.accent,
            "tabs": tab_list(app),
            "active": t.id,
            "url": if web { &t.url } else { "" },
            "isPrivate": t.is_private,
            "loading": t.loading,
            "canBack": can_back,
            "canForward": can_forward,
            "bookmarked": bookmarked,
            "secure": t.url.starts_with("https:"),
            "web": web,
            "suggestions": suggestions,
            "suggest": app.suggest_items.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>(),
            "adblock": d.settings.adblock,
            "shielded": tabs::shielded(app, &t.page_host),
            "blocked": t.blocked,
        }),
    );
}

pub fn push_app(app: &App) {
    let Some(a) = app.appw.as_ref() else { return };
    if !app.app_ready {
        return;
    }
    let Some(t) = tabs::active_tab(app) else { return };
    let d = &app.store.data;
    let view = if app.panel.is_empty() {
        "home"
    } else {
        app.panel.as_str()
    };
    let bookmarks: &[Link] = if app.panel == "bookmarks" {
        &d.bookmarks
    } else {
        &[]
    };
    let history: &[Link] = if app.panel == "history" {
        &d.history
    } else {
        &[]
    };
    let sources: Vec<String> = if app.panel == "import" {
        crate::import_source_names()
    } else {
        Vec::new()
    };
    let rules = app.blocker.as_ref().map(|b| b.rules).unwrap_or(0);
    // Night task 12: the list is only fetched while the extensions panel is
    // open, so opening a tab never pays for it.
    let exts: Vec<extensions::ExtInfo> =
        if app.panel == "extensions" && app.ext_ctl.is_some() {
            extensions::list(app).unwrap_or_default()
        } else {
            Vec::new()
        };

    post(
        &a.core,
        &json!({
            "t": "data",
            "view": view,
            "isPrivate": t.is_private,
            "settings": d.settings,
            "bookmarks": bookmarks,
            "history": history,
            "sources": sources,
            "importing": app.importing,
            "importResult": app.import_result,
            "passwords": app.imported_passwords.iter().map(|p| json!({"url": p.url, "user": p.user, "password": p.password})).collect::<Vec<_>>(),
            "rules": rules,
            "updating": app.updating,
            "reading": d.reading,
            "shortcuts": d.shortcuts,
            "groups": d.groups,
            "notes": d.notes,
            "tabs": tab_list(app),
            "blocked": app.blocked_url,
            "startup": crate::platform_startup_enabled(),
            "suggest": app.suggest_items.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>(),
            "extensions": exts,
        }),
    );
}

// ---------- command dispatch ----------

pub fn command(ptr: *mut App, from_bar: bool, c: String, a: String, b: String) {
    let app = unsafe { &mut *ptr };
    if c == "ready" {
        if from_bar {
            app.bar_ready = true;
            push_state(app);
        } else {
            app.app_ready = true;
            push_app(app);
        }
        return;
    }
    let Some(active_id) = app.active_id else { return };
    let target_id = a.parse::<i64>().ok().filter(|id| tabs::tab_by_id(app, *id).is_some());
    let active_private = tabs::active_tab(app).map(|t| t.is_private).unwrap_or(false);
    let engine = app.store.data.settings.engine.clone();

    match c.as_str() {
        "go" => {
            let resolved = nav::resolve(&a, &engine);
            tabs::open_url(ptr, resolved, b == "new", active_private);
        }
        "open" => {
            // Normalize like `go` does: dropped file URIs may arrive as
            // file://C:/... or with spaces, which allowed() would reject raw.
            let u = nav::resolve(&a, &engine).unwrap_or(a);
            tabs::open_url(ptr, Some(u), b == "new", active_private);
        }
        "suggestOpen" => {
            // Fetch on a worker thread: the old synchronous fetch blocked the UI
            // thread for seconds, so later keystrokes/tab switches were delayed and
            // stale results landed after the user had moved on. The generation +
            // tab + query check drops any result that is no longer current.
            app.suggest_gen += 1;
            let gen = app.suggest_gen;
            app.suggest_query = a.trim().to_string();
            app.suggest_tab = app.active_id;
            app.suggest_items.clear();
            if !a.trim().is_empty() && !active_private {
                let query = a.trim().to_string();
                let raw = ptr as usize;
                std::thread::spawn(move || {
                    let remote = crate::fetch_suggestions(&query);
                    let ptr = raw as *mut App;
                    unsafe { crate::defer_raw(ptr, move || {
                        let app = &mut *ptr;
                        if app.suggest_gen != gen || app.suggest_query != query
                            || app.suggest_tab != app.active_id || app.destroyed {
                            return;
                        }
                        let q = query.to_lowercase();
                        let mut seen = std::collections::HashSet::new();
                        let mut items: Vec<(String, String)> = Vec::new();
                        for l in app.store.data.bookmarks.iter().chain(app.store.data.history.iter().take(150)) {
                            if (l.url.to_lowercase().contains(&q) || l.title.to_lowercase().contains(&q)) && seen.insert(l.url.clone()) {
                                items.push((l.url.clone(), if l.title.is_empty() { l.url.clone() } else { l.title.clone() }));
                            }
                            if items.len() >= 6 { break; }
                        }
                        for s in remote {
                            if seen.insert(s.clone()) { items.push((s.clone(), s)); }
                            if items.len() >= 10 { break; }
                        }
                        app.suggest_items = items;
                        push_app(&*ptr);
                        push_state(&*ptr);
                    }); }
                });
            }
        }
        "suggestClose" => {
            app.suggest_gen += 1;
            app.suggest_query.clear();
            app.suggest_tab = None;
            if !app.suggest_items.is_empty() { app.suggest_items.clear(); push_app(unsafe { &*ptr }); push_state(unsafe { &*ptr }); }
        }
        "suggestLayout" => crate::layout(ptr),
        "fill" => {
            if let Some(b) = &app.bar { crate::post(&b.core, &serde_json::json!({ "t": "setAddress", "value": a })); }
        }
        "newtab" => tabs::new_tab(ptr, false),
        "private" => tabs::new_tab(ptr, true),
        "select" => {
            if let Some(id) = target_id {
                tabs::select_tab(ptr, id);
            }
        }
        "close" => {
            if let Some(id) = target_id {
                tabs::close_tab(ptr, id);
            }
        }
        "move" => tabs::move_tab(ptr, &a, &b),
        "tabmenu" => {
            if let Some(id) = target_id {
                crate::on_tab_menu(ptr, id);
            }
        }
        "menu" => crate::on_main_menu(ptr),
        "back" => {
            if !app.panel.is_empty() {
                app.panel.clear();
                tabs::show_active(ptr);
            } else if let Some(t) = tabs::active_tab_mut(app) {
                if t.home && t.core.is_some() {
                    t.home = false;
                    tabs::show_active(ptr);
                } else if t.can_go_back() {
                    if let Some(core) = &t.core {
                        unsafe {
                            let _ = core.GoBack();
                        }
                    }
                }
            }
        }
        "forward" => {
            if let Some(t) = tabs::active_tab(app) {
                if t.can_go_forward() {
                    if let Some(core) = &t.core {
                        unsafe {
                            let _ = core.GoForward();
                        }
                    }
                }
            }
        }
        "reload" => {
            let mut need_push = false;
            if let Some(t) = tabs::active_tab_mut(app) {
                if !t.home {
                    if let Some(core) = &t.core {
                        if t.loading {
                            unsafe {
                                let _ = core.Stop();
                            }
                            t.loading = false;
                            need_push = true;
                        } else {
                            unsafe {
                                let _ = core.Reload();
                            }
                        }
                    }
                }
            }
            if need_push {
                push_state(app);
            }
        }
        "home" => {
            // Night task 7: a configured homepage opens in the active tab, otherwise
            // the built-in home pane (C# has no homepage setting, this is new).
            let homepage = app.store.data.settings.homepage.clone();
            if !homepage.is_empty() {
                let private = tabs::active_tab(app).map(|t| t.is_private).unwrap_or(false);
                tabs::open_url(ptr, Some(homepage), false, private);
            } else {
                if let Some(t) = tabs::active_tab_mut(app) {
                    t.home = true;
                }
                app.panel.clear();
                tabs::show_active(ptr);
            }
        }
        "panel" => {
            let next = if app.panel == a { "" } else { a.as_str() };
            if next == "import" {
                app.import_result.clear();
            }
            if next == "extensions" {
                let _ = extensions::ensure_controller(ptr);
            }
            let next = next.to_string();
            tabs::show_panel(ptr, &next);
        }
        "leave" => {
            app.panel.clear();
            tabs::show_active(ptr);
        }
        "star" => {
            let Some(t) = tabs::active_tab(app) else { return };
            if t.home || t.url.is_empty() {
                return;
            }
            let url = t.url.clone();
            let title = t.title.clone();
            let is_private = t.is_private;
            let already = app.store.data.bookmarks.iter().any(|x| x.url == url);
            if is_private && !already {
                let prompt = loc(
                    app,
                    "Save this private address in your normal bookmarks?",
                    "Diese private Adresse in den normalen Lesezeichen speichern?",
                )
                .to_string();
                if !crate::platform_confirm_yes_no(app.hwnd, &prompt) {
                    return;
                }
            }
            Store::toggle(&mut app.store.data.bookmarks, &url, &title);
            tabs::save_and_push(ptr);
        }
        "delBookmark" => {
            app.store.data.bookmarks.retain(|x| x.url != a);
            tabs::save_and_push(ptr);
        }
        "delHistory" => {
            app.store.data.history.retain(|x| x.url != a);
            tabs::save_and_push(ptr);
        }
        "clearHistory" => {
            app.store.data.history.clear();
            tabs::save_and_push(ptr);
        }
        "addShortcut" => {
            let title = a.trim().to_string();
            if let Some(u) = nav::resolve(&b, &engine) {
                if !title.is_empty() && app.store.data.shortcuts.len() < 8 {
                    app.store.data.shortcuts.push(Link::new(u, title));
                    tabs::save_and_push(ptr);
                }
            }
        }
        "delShortcut" => {
            app.store.data.shortcuts.retain(|x| x.url != a);
            tabs::save_and_push(ptr);
        }
        "set" => set_setting(ptr, &a, &b),
        "clearData" => clear_data(ptr),
        "pickWallpaper" => crate::on_pick_wallpaper(ptr),
        "importPasswordsFile" => crate::on_pick_password_file(ptr),
        "import" => crate::on_run_import(ptr, a, b),
        "shield" => tabs::toggle_shield(ptr),
        "updateFilters" => crate::on_update_filters(ptr),
        "startup" => {
            let on = a.eq_ignore_ascii_case("true");
            crate::on_set_startup(ptr, on);
            push_app(unsafe { &*ptr });
        }
        // Features.cs commands.
        "readLater" => read_later(ptr),
        "delReading" => {
            app.store.data.reading.retain(|x| x.url != a);
            tabs::save_and_push(ptr);
        }
        "toggleRead" => {
            if let Some(link) = app.store.data.reading.iter_mut().find(|x| x.url == a) {
                link.read = !link.read;
                tabs::save_and_push(ptr);
            }
        }
        "notes" => {
            let capped: String = a.chars().take(100_000).collect();
            app.store.data.notes = capped;
            tabs::changed(ptr);
        }
        "saveGroup" => {
            let name = a.trim().to_string();
            let pages: Vec<Link> = app
                .tabs
                .iter()
                .filter(|x| !x.is_private && !x.home && !x.url.is_empty())
                .map(|x| Link::new(x.url.clone(), x.title.clone()))
                .collect();
            if name.is_empty() || pages.is_empty() {
                let msg = loc(
                    app,
                    "Open some websites and enter a name first.",
                    "Öffne zuerst Websites und gib einen Namen ein.",
                );
                toast(app, msg);
                return;
            }
            app.store.data.groups.retain(|g| g.name != name);
            app.store.data.groups.push(Group { name, pages });
            tabs::save_and_push(ptr);
        }
        "openGroup" => {
            let pages = app
                .store
                .data
                .groups
                .iter()
                .find(|g| g.name == a)
                .map(|g| g.pages.clone());
            let Some(pages) = pages else { return };
            if app.tabs.len() + pages.len() > tabs::MAX_TABS {
                let msg = loc(app, "Not enough free tabs.", "Nicht genug freie Tabs.");
                toast(app, msg);
                return;
            }
            let mut first = None;
            for p in pages {
                if !nav::allowed(&p.url) {
                    continue;
                }
                let id = tabs::add_tab(app, false);
                if let Some(t) = tabs::tab_by_id_mut(app, id) {
                    t.url = p.url;
                    t.title = p.title;
                    t.home = false;
                }
                if first.is_none() {
                    first = Some(id);
                }
            }
            if let Some(id) = first {
                tabs::select_tab(ptr, id);
            }
        }
        "delGroup" => {
            app.store.data.groups.retain(|g| g.name != a);
            tabs::save_and_push(ptr);
        }
        "mini" => mini(ptr, active_id, false),
        // Night task 12: manage browser extensions on the "sites" profile.
        "ext" => {
            let r = match a.as_str() {
                "install" => extensions::install(ptr, &b),
                "toggle" => extensions::toggle(ptr, &b),
                "remove" => extensions::remove(ptr, &b),
                _ => Ok(()),
            };
            if let Err(e) = r {
                toast(app, &e.0);
            }
            crate::push_app(app);
        }
        "action" => {
            app.panel.clear();
            tabs::show_active(ptr);
            match a.as_str() {
                "newtab" => tabs::new_tab(ptr, false),
                "private" => tabs::new_tab(ptr, true),
                "reopen" => tabs::reopen_closed(ptr),
                "mini" => mini(ptr, active_id, false),
                "readLater" => read_later(ptr),
                other => tabs::show_panel(ptr, other),
            }
        }
        _ => {}
    }
}

fn set_setting(ptr: *mut App, key: &str, value: &str) {
    let app = unsafe { &mut *ptr };
    let on = value.eq_ignore_ascii_case("true");
    let s = &mut app.store.data.settings;
    match key {
        "lang" => s.lang = if value == "de" { "de" } else { "en" }.into(),
        "engine" => {
            if nav::engines().iter().any(|(k, _)| *k == value) {
                s.engine = value.into();
            }
        }
        // Night task 7: homepage URL for the Home button (empty = built-in home pane).
        "homepage" => s.homepage = value.trim().chars().take(2048).collect(),
        "wallpaper" => s.wallpaper = value.into(),
        "accent" => {
            if is_hex_color(value) {
                s.accent = value.into();
            }
        }
        "motion" => s.motion = on,
        "httpsOnly" => s.https_only = on,
        "history" => s.history = on,
        "restore" => s.restore = on,
        "rememberClosed" => {
            s.remember_closed = on;
            if !on {
                app.closed.clear();
            }
        }
        "autoMini" => s.auto_mini = on,
        "adblock" => s.adblock = on,
        "name" => s.name = value.trim().chars().take(30).collect(),
        "savePasswords" => {
            s.save_passwords = on;
            tabs::apply_password_setting(app, on);
        }
        _ => {}
    }
    tabs::save_and_push(ptr);
}

fn is_hex_color(v: &str) -> bool {
    let bytes = v.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

pub fn read_later(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    let Some(t) = tabs::active_tab(app) else { return };
    if t.home || t.url.is_empty() || t.is_private {
        let msg = loc(
            app,
            "Open a normal website first.",
            "Öffne zuerst eine normale Website.",
        );
        toast(app, msg);
        return;
    }
    let url = t.url.clone();
    let title = t.title.clone();
    let added = Store::toggle(&mut app.store.data.reading, &url, &title);
    let msg = loc(
        app,
        if added {
            "Saved for later."
        } else {
            "Removed from reading list."
        },
        if added {
            "Zum Später-Lesen gespeichert."
        } else {
            "Von der Leseliste entfernt."
        },
    )
    .to_string();
    tabs::save_and_push(ptr);
    let app = unsafe { &mut *ptr };
    toast(app, &msg);
}

pub fn mini(ptr: *mut App, tab_id: i64, quiet: bool) {
    let app = unsafe { &*ptr };
    let Some(t) = tabs::tab_by_id(app, tab_id) else { return };
    let Some(core) = t.core.clone() else { return };
    const JS: &str = "(()=>{const v=[...document.querySelectorAll('video')].find(v=>!v.paused&&!v.ended&&v.videoWidth>0);\
if(!v||!document.pictureInPictureEnabled)return 'none';v.disablePictureInPicture=false;v.requestPictureInPicture().catch(()=>{});return 'ok'})()";
    let args = json!({
        "expression": JS,
        "userGesture": true,
        "returnByValue": true
    })
    .to_string();
    unsafe {
        let m = wstr("Runtime.evaluate");
        set_wstr(m, "Runtime.evaluate");
        let p = wstr(&args);
        set_wstr(p, &args);
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |hr, json_out| {
                if quiet || (*ptr).destroyed {
                    return Ok(());
                }
                let app = &mut *ptr;
                if hr.is_err() {
                    let msg = loc(
                        app,
                        "No playing video found on this page.",
                        "Auf dieser Seite läuft kein Video.",
                    );
                    toast(app, msg);
                    return Ok(());
                }
                let out = json_out.to_string();
                if !out.contains("\"ok\"") {
                    let msg = loc(
                        app,
                        "No playing video found on this page.",
                        "Auf dieser Seite läuft kein Video.",
                    );
                    toast(app, msg);
                }
                Ok(())
            },
        ));
        let _ = core.CallDevToolsProtocolMethod(m, p, &handler);
        free_wstr(m);
        free_wstr(p);
    }
}

pub fn auto_mini(ptr: *mut App, tab_id: i64, leaving: bool) {
    let app = unsafe { &*ptr };
    if !app.store.data.settings.auto_mini {
        return;
    }
    let Some(t) = tabs::tab_by_id(app, tab_id) else { return };
    let Some(core) = t.core.clone() else { return };
    if leaving {
        mini(ptr, tab_id, true);
    } else {
        tabs::execute_script(
            &core,
            "document.pictureInPictureElement&&document.exitPictureInPicture()",
        );
    }
}

fn clear_data(ptr: *mut App) {
    let app = unsafe { &mut *ptr };
    let prompt = loc(
        app,
        "Close all website tabs and delete cookies, cache and history?",
        "Alle Website-Tabs schließen und Cookies, Cache und Verlauf löschen?",
    )
    .to_string();
    if !crate::platform_confirm_yes_no(app.hwnd, &prompt) {
        return;
    }
    for mut t in app.tabs.drain(..) {
        t.close_view();
    }
    app.closed.clear();
    app.active_id = None;

    let temp_pane = unsafe {
        WindowsAndMessaging::CreateWindowExW(
            Default::default(),
            windows::core::w!("YozoraPane"),
            windows::core::w!(""),
            WindowsAndMessaging::WS_CHILD,
            0,
            0,
            10,
            10,
            Some(app.hwnd),
            None,
            None,
            None,
        )
        .ok()
    };
    let cleared = temp_pane.and_then(|pane| {
        let res = tabs::create_temp_view_sync(app, pane);
        match res {
            Ok((ctrl, core)) => {
                if let Ok(c13) = core.cast::<ICoreWebView2_13>() {
                    if let Ok(profile) = unsafe { c13.Profile() } {
                        if let Ok(p2) = profile.cast::<ICoreWebView2Profile2>() {
                            let _ = ClearBrowsingDataCompletedHandler::wait_for_async_operation(
                                Box::new(move |handler| unsafe {
                                    p2.ClearBrowsingDataAll(&handler)
                                        .map_err(webview2_com::Error::WindowsError)
                                }),
                                Box::new(|hr| {
                                    hr?;
                                    Ok(())
                                }),
                            );
                        }
                    }
                }
                unsafe {
                    let _ = ctrl.Close();
                    let _ = WindowsAndMessaging::DestroyWindow(pane);
                }
                Some(())
            }
            Err(_) => {
                unsafe {
                    let _ = WindowsAndMessaging::DestroyWindow(pane);
                }
                None
            }
        }
    });

    app.store.data.history.clear();
    tabs::new_tab(ptr, false);
    tabs::save_and_push(ptr);
    let app = unsafe { &mut *ptr };
    if cleared.is_some() {
        let msg = loc(app, "Browsing data deleted.", "Browserdaten gelöscht.");
        toast(app, msg);
    } else {
        let msg = loc(
            app,
            "Could not delete data.",
            "Daten konnten nicht gelöscht werden.",
        );
        toast(app, msg);
    }
}

// ---------- keyboard shortcuts (Commands.cs::OnKey + Features.cs::FeatureKey) ----------

pub fn on_key(ptr: *mut App, args: &ICoreWebView2AcceleratorKeyPressedEventArgs) {
    unsafe {
        if (*ptr).destroyed {
            return;
        }
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP;
        if args.KeyEventKind(&mut kind).is_err() {
            return;
        }
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
            && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
        {
            return;
        }
        let mut vk = 0u32;
        if args.VirtualKey(&mut vk).is_err() {
            return;
        }
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let alt = GetKeyState(VK_MENU.0 as i32) < 0;

        let action: Option<Box<dyn FnOnce()>> = if ctrl && !alt {
            match vk {
                0x54 => {
                    // T
                    if shift {
                        Some(Box::new(move || tabs::reopen_closed(ptr)))
                    } else {
                        Some(Box::new(move || tabs::new_tab(ptr, false)))
                    }
                }
                0x4E if shift => Some(Box::new(move || tabs::new_tab(ptr, true))), // Ctrl+Shift+N
                0x57 => Some(Box::new(move || {
                    if let Some(id) = (*ptr).active_id {
                        tabs::close_tab(ptr, id);
                    }
                })), // W
                0x4C | 0x4B => Some(Box::new(move || {
                    let app = &*ptr;
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(app.bar_pane));
                    if let Some(b) = &app.bar {
                        post(&b.core, &json!({ "t": "focus" }));
                    }
                })), // L / K
                0x44 => Some(Box::new(move || {
                    command(ptr, true, "star".into(), String::new(), String::new());
                })), // D
                0x48 => Some(Box::new(move || tabs::show_panel(ptr, "history"))), // H
                0x4F if shift => Some(Box::new(move || tabs::show_panel(ptr, "bookmarks"))), // Shift+O
                0x52 => Some(Box::new(move || {
                    command(ptr, true, "reload".into(), String::new(), String::new());
                })), // R
                0x09 => {
                    let step = if shift { -1 } else { 1 };
                    Some(Box::new(move || tabs::cycle_tab(ptr, step)))
                } // Tab
                0xBB | 0x6B => Some(Box::new(move || tabs::zoom(ptr, 1.1))), // + / Add
                0xBD | 0x6D => Some(Box::new(move || tabs::zoom(ptr, 1.0 / 1.1))), // - / Sub
                0x30 | 0x60 => Some(Box::new(move || tabs::zoom(ptr, 0.0))), // 0 / Num0
                0x31..=0x39 => {
                    let idx = if vk == 0x39 {
                        usize::MAX
                    } else {
                        (vk - 0x31) as usize
                    };
                    Some(Box::new(move || {
                        let app = &*ptr;
                        if app.tabs.is_empty() {
                            return;
                        }
                        let i = if idx == usize::MAX {
                            app.tabs.len() - 1
                        } else {
                            idx
                        };
                        if let Some(t) = app.tabs.get(i) {
                            let id = t.id;
                            tabs::select_tab(ptr, id);
                        }
                    }))
                }
                0x50 | 0x41 if shift => Some(Box::new(move || tabs::show_panel(ptr, "commands"))),
                0x42 if shift => Some(Box::new(move || read_later(ptr))),
                0x4D if !shift => Some(Box::new(move || tabs::toggle_mute(ptr))),
                _ => None,
            }
        } else if alt && vk == 0x25 {
            // Alt+Left
            Some(Box::new(move || {
                command(ptr, true, "back".into(), String::new(), String::new());
            }))
        } else if alt && vk == 0x27 {
            // Alt+Right
            Some(Box::new(move || {
                command(ptr, true, "forward".into(), String::new(), String::new());
            }))
        } else if alt && vk == 0x24 {
            // Alt+Home
            Some(Box::new(move || {
                command(ptr, true, "home".into(), String::new(), String::new());
            }))
        } else if vk == 0x74 {
            // F5
            Some(Box::new(move || {
                command(ptr, true, "reload".into(), String::new(), String::new());
            }))
        } else if vk == 0x1B && !(&(*ptr).panel).is_empty() {
            // Escape closes open panel
            Some(Box::new(move || {
                (*ptr).panel.clear();
                tabs::show_active(ptr);
            }))
        } else {
            None
        };

        if let Some(f) = action {
            let _ = args.SetHandled(true);
            defer(ptr, f);
        }
    }
}

// ---------- small self-contained base64 encoder (for favicons) ----------

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

// Silence unused import warning when PWSTR is referenced only via CoTaskMemPWSTR helpers.
#[allow(dead_code)]
fn _unused(_: PWSTR) {}
