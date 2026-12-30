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

## Night checks 1–3 ✅ committed (6d570b7)
- **guard()** now uses `blocker.should_block_navigation(&uri, &prev_host)` for page navigations (whole-host rules only, another site only, never without a previous page) instead of the broad `should_block(..., Kind::FRAME)`.
- **filter_dirs()** adds `<project root>/source` so a clean build finds `source\filters` without a manual copy.
- **Private tabs**: every ad-log call site passes its tab's `is_private`; new `ad_log_priv(folder, line, is_private)` skips the log entirely for private tabs (NewWindowRequested uses the parent tab's privacy since the child inherits it). Dead `ad_log` wrapper removed. Build clean, 16 tests pass.

**Test steps:** debug build → open a normal site with an ad redirect and confirm `<profile>/adblock-debug.log` gets NAV-BLOCKED/ALLOW-DOC lines; repeat in a private tab and confirm nothing is appended for it. Settings → "Update filter lists" should not warn about missing lists on a fresh clone.

## Task 5 — Remaining "pending" stubs ✅ built, not tested in app
**Problem:** three toast-only stubs in main.rs: `on_pick_wallpaper`, `on_update_filters`, `on_set_startup` (+ `platform_startup_enabled()` returned false).

**Changes — rs/app/src/main.rs (ports of Commands.cs PickWallpaper/SetStartup/Protection.cs UpdateFilters):**
- New constants from C# verbatim: `LIST_URLS` = the three easylist.to URLs (same order as FILTER_LISTS), `RUN_KEY` = HKCU Run key path as UTF-16 literals.
- `platform_startup_enabled()`: RegOpenKeyExW(HKCU, RUN_KEY) + RegQueryValueExW("Yozora") — any value type counts, like C# GetValue != null. push_app now sends the real state.
- `on_pick_wallpaper(ptr)`: GetOpenFileNameW (Controls::Dialogs, long-path buffer 32768 u16, filter "Image or video|*.png;…", OFN_EXPLORER|HIDEREADONLY|FILEMUSTEXIST) → extension whitelist (.png/.jpg/.jpeg/.webp/.gif/.mp4/.webm, else silent return like C#) → 300 MB cap with toast "Files up to 300 MB only." → copy into <profile>/Wallpapers as `custom-<now><ext>` (unique name so a shown video is never locked) → delete every other custom-* file (ignore errors, like C#'s try/catch IOException) → settings.customFile = name, wallpaper = "custom", save_and_push.
- `on_update_filters(ptr)`: guard on app.updating; worker thread downloads each LIST_URLS entry with ureq Agent 60 s timeout into memory, validates (>= 20000 bytes AND first line starts with `[Adblock`, else Err), writes `<profile>/Filters/<name>.new`, deletes old final + renames. defer_raw back to UI: `updating = false` on BOTH success and failure; success → toast "Filter lists updated." + load_filters_async (which prefers <profile>/Filters over the bundled filters/); failure → toast "Update failed: …". push_app after either so the button re-enables.
- `on_set_startup(ptr, on)`: RegCreateKeyExW(HKCU Run, KEY_SET_VALUE) → on: RegSetValueExW("Yozora", REG_SZ, quoted exe path NUL-terminated UTF-16); off: RegDeleteValueW (C# DeleteValue(..., false), missing is fine). Not run by the dev yet — code only.

**Test steps:** Settings panel → "Update filter lists": button shows "Updating…" and re-enables after; <profile>/Filters/ contains the three .txt files; reload loads them. Toggle startup on/off in settings, verify HKCU\…\Run Yozora value appears/disappears (regedit) and restarts correctly. Wallpaper picker: Settings → pick a .png/.mp4 → copied to Wallpapers as custom-*, old custom-* removed, wallpaper switches to custom; >300 MB file shows the toast.

## Task 6 — Remaining REVIEW.md items (next)
