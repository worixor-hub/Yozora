# REPORT.md — night shift

Status legend per task: ✅ built+committed | ⚠️ needs testing in app | ❌ skipped.
Build/test commands run from `rs\`: `cargo build`, `cargo test`.

## Task 1 — Ad redirects & pop-ups ✅ built, not tested in app
**Problem:** site redirects to ad pages in Rust but not C#. Root cause: WebView2 fires
NavigationStarting *before* WebResourceRequested and updates `t.navigating`; the Document
request for an ad redirect then matched the "top-level document you asked for" skip in
`wire_shield`, so it slipped through. (C# has the same structure but its filter sets are
loaded, which changes what should_block sees; Rust also lacked any navigation-level check.)

**Changes — rs/app/src/tabs.rs:**
- `guard()` now checks ad blocking at NavigationStarting with the PREVIOUS page's host:
  if shielded and `blocker.should_block(uri, prev_host, Kind::FRAME)` → cancel + log.
  Catches script/meta redirects before the ad document loads (parity with uBlock-style nav check).
- NewWindowRequested: logs POPUP-TAB / POPUP-BLOCKED(scheme) / POPUP-IGNORED; helper `_nwr_uri()`.
- `ad_log(folder, line)` — decision log to `<profile>/adblock-debug.log`, debug builds only
  (`cfg!(debug_assertions)` guard; release returns immediately). Lines: BLOCK <uri> page=… ctx=…,
  ALLOW-DOC(…), NAV-BLOCKED(ad redirect|scheme), POPUP-TAB/BLOCKED/IGNORED.

**Test steps (app):** build debug, run `rs\target\debug\yozora.exe`, visit an ad-heavy site
that previously redirected; check shield count increments and `%LOCALAPPDATA%\Yozora\adblock-debug.log`
grows with BLOCK lines. Release builds must produce no log file.

## Task 2 — Filter list discovery after clean build ✅ built, not tested in app
**Problem:** `filter_file()` only checked `<profile>/Filters/<name>` and `exe_dir/filters/<name>`. A clean debug build runs from `rs/target/debug/` with no filters folder there → blocker loads zero rules silently.

**Changes — rs/app/src/main.rs:**
- New `App.filter_dirs: Vec<PathBuf>` + `filter_dirs(exe_dir)` = [exe_dir, CARGO_MANIFEST_DIR/../.. (= project root), CARGO_MANIFEST_DIR (= rs/app)]. Project root has filters/ (easylist.txt etc.), so a debug build now finds them.
- `filter_file()` checks each filter_dir's `filters/<name>` before falling back to the C# exe-relative path.
- Warning: missing lists collected in `load_filters_async`; toast "No filter lists found. Missing: …" when blocker.rules == 0, or "Filter list not found: <first>" for partial loads (C# LoadFilters silently skipped; user asked for explicit warning).

**Test steps:** run debug exe from rs/target/debug → no toast, shield count > 0 on ad-heavy site. Temporarily rename project filters/ folder → toast appears at startup.

## Task 3 — Browser import like Import.cs ✅ built, not tested in app
**Problem:** `import_source_names()` returned empty and `on_run_import` was a "pending" toast. The yozora-importer crate (find/read/merge) existed but nothing called it.

**Changes — rs/app/src/main.rs:**
- `browser_sources()` = Import.Find(LOCALAPPDATA, APPDATA) via yozora_importer::find; used by import_source_names() so the panel lists real profiles (commands.rs push_app already calls it).
- `on_run_import(ptr, name, what)` ported from Protection.cs RunImport: find source by NAME (page sends list names only), guard `importing`, set importing=true + clear result + push_app; worker thread does read() (bookmarks/history flags from `what` string); defer_raw back to UI thread → merge into store.data, build localized result "<name>: N bookmarks and M history entries added." (+ Problem: … when errors), save_and_push. Same pointer-crossing contract as load_filters_async.
- Note: importer crate was already wired in rs/app/Cargo.toml (warning gone).

**Test steps:** open app → menu/panel "Import from another browser" → sources listed; check Bookmarks and/or History, press Import → result line appears with counts. Second import of same source adds 0.

## Task 4 — Main menu + tab menu like MainForm.cs ✅ built, not tested in app
**Problem:** `on_main_menu`/`on_tab_menu` were "pending platform.rs" toasts. C# Commands.cs TabMenu/MainMenu build WinForms ContextMenus at Cursor.Position.

**Changes — rs/app/src/main.rs:**
- New `track_menu(ptr, items: &[(u32,String)], run)`: CreatePopupMenu → AppendMenuW per item (id 0 = MF_SEPARATOR; text via existing wstr/set_wstr/free_wstr helpers) → GetCursorPos → SetForegroundWindow(owner=GA_ROOT of app.hwnd so the menu isn't clipped by child panes) → TrackPopupMenu(TPM_RETURNCMD|TPM_RIGHTBUTTON) — with RETURNCMD the returned BOOL.0 IS the command id → dispatch → DestroyMenu.
- `on_tab_menu(ptr, tab_id)` (C# TabMenu :276): Pin/Unpin (flip + tabs::changed), Duplicate (!home && !url.empty → open_url(url,true,is_private)), Mute/Unmute (only when core exists; set_muted(!muted())), Close, "Close other tabs" (only shown when a non-pinned other tab exists; ids snapshotted first like C# ToList()).
- `on_main_menu(ptr)` (C# MainMenu :289 + Features.cs): New tab Ctrl+T / New private tab Ctrl+Shift+N / Reopen closed tab Ctrl+Shift+T → tabs::reopen_closed, Bookmarks/History panels, Import panel (clears import_result like C#), Reading list, Save page for later Ctrl+Shift+B, Tab groups, Notes, Mini player (commands::mini(active,false)), Settings. All items loc(en/de) with accelerator text after \t.
- Build warnings fixed: unnecessary unsafe blocks in the new closures + load_filters_async missing-list block; SetForegroundWindow BOOL now `let _ =`.

**Test steps:** right-click a tab → menu appears at cursor with Pin/Duplicate/Mute/Close(+others); click each item, verify behavior. Right-click empty bar area / use menu button → main menu; try New private tab, Reopen closed tab, Settings, Import (result line), Mini player.

## Task 5 — Remaining "pending" stubs (in progress)
