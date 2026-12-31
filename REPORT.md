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

## Task 6 — Remaining REVIEW.md items ✅ committed (01395f7)
**Changes:**
- **rs/importer/src/lib.rs**: `LIMIT = 5000` + new `TOP_LIMIT = 60`; all five queries pass the right limit (both visit_count DESC lists get TOP_LIMIT, matching C# Import.cs). New `copy_shared()` replaces fs::copy in WithCopy: CreateFileW with GENERIC_READ + FILE_SHARE_READ|WRITE|DELETE so a running source browser can't hold an exclusive lock; 64 KB ReadFile loop. Non-Windows fallback keeps fs::copy.
- **rs/importer/Cargo.toml**: windows 0.62 dep (Win32_Foundation, Win32_Security, Win32_System_IO, Win32_Storage_FileSystem).
- **rs/core/src/nav.rs**: `is_plain_http` now uses full Uri.IsLoopback parity — whole 127/8 range via url::Host Ipv4/Ipv6 is_loopback(), ::1, localhost and *.localhost (C# Nav.cs IsPlainHttp). Tests extended: http://127.0.0.2/, http://[::1]:3000/, http://foo.localhost/ all rejected.
- **rs/app/src/tabs.rs** FaviconChanged handler: C# Protection.cs parity — empty stream or oversized icon now *clears* the tab icon (before it kept the old one); push_state after either way.
- **rs/app/src/main.rs**: `check_webview2_runtime()` before run() calls GetAvailableCoreWebView2BrowserVersionString via webview2-com-sys 0.39 direct dep; on failure MessageBoxW "The Microsoft Edge WebView2 Runtime could not be loaded…" (C# Program.cs).
- **rs/app/Cargo.toml**: added webview2-com-sys = "0.39".

**Test steps:** clean build finds source\filters and imports work with a browser running (no lock errors). Open http://127.0.0.2:port/ test page → allowed, not upgraded to https. Import history from Chrome while Chrome is open → succeeds. Visit a site without favicon → tab icon empty; clear it again after an oversized one.


## Task 7 — Import switches ✅ committed (19f3f96)
**Feature:** per-source import options: bookmarks, history, default search engine, homepage. C# has no engine/homepage import (bookmarks+history only), so these two are new behavior beyond C#.

**Changes:**
- **rs/core/src/store.rs**: `Settings.homepage: String` (default empty = built-in home pane).
- **rs/importer/src/lib.rs**: `Imported` gains `engine: Option<String>` + `homepage: Option<String>`; new `read_opts(s, bookmarks, history, engine, homepage)` (old `read()` delegates with flags off).
  - Chromium engine: `default_search_provider_data.template_url_data.url` from "Secure Preferences", falling back to "Preferences" (Secure first, missing file continues to the next). The Web Data `keywords` table is NOT used — its first enabled row isn't the user's default.
  - Chromium homepage: `homepage` in Preferences, skipped when `homepage_is_newtabpage` is true; http/https/file only.
  - Firefox engine: `browser.search.order.1` (fallback `browser.search.defaultengine`) from prefs.js (UTF-8 or UTF-16 BOM); Firefox homepage: `browser.startup.homepage` from prefs.js.
  - Engine mapping → keys `ddg`/`google`/`bing`/`startpage`: URL matching on duckduckgo/bing/startpage/google. (Chromium keyword URLs like `…?q={searchTerms}` are lowercased-matched.)
- **rs/app/src/main.rs** `on_run_import`: parses `searchengine`/`homepage` from the `what` flags; after merge applies `settings.engine` / `settings.homepage`; result toast lists both ("Search engine: ddg. Homepage: https://….").
- **rs/app/src/commands.rs**: `set("homepage", value)` (≤2048 chars); Home button opens `settings.homepage` in the active tab when set (private-aware via `open_url`), otherwise the built-in home pane as before.
- **rs/app/ui/app.js**: import panel gains "Search engine" + "Homepage" checkboxes; settings panel gains a Homepage text field; panel note updated ("Bookmarks, history, the search engine and the homepage are copied…").
- **Tests** (`import_engine_and_homepage`): fake Brave profile with Secure Preferences (DuckDuckGo default), a Web Data keywords table whose first row is **bing** (proves keywords are ignored), Firefox fixture with prefs.js (ddg + homepage). Asserts per-source values, exact chromium homepage, plain `read()` stays empty. Fixed along the way: `engine_from_name` now maps plain "ddg" (Firefox stores the short name); fixture got the Bookmarks/History/places.sqlite files `find()` requires.

**Firefox detection caveat:** `find()` scans `%APPDATA%\Mozilla\Firefox\Profiles\<profile>\places.sqlite` and reads `prefs.js` — unchanged layout/names as of current Firefox, and prefs.js user_pref lines are a stable format. Verified only against the synthetic fixture; could not be verified against a real installed Firefox profile without browsing/installing one.

**Test steps:** debug build → panel → Import: list a Brave/Chrome/Edge profile; tick all four boxes and import; toast ends with "Search engine: … Homepage: …"; `settings.json` under the profile shows `engine`/`homepage`. Untick the engine box → engine unchanged. Home button opens the imported homepage; clear the Homepage field in Settings → Home shows the built-in pane again.

## Task 8 — Accent color presets ✅ built, not tested in app
**Feature:** 8 preset accent colors + custom picker in Settings > Appearance. C# only had the single color picker (regex-validated `accent` in Commands.cs), so the presets are new beyond C#.

**Changes (UI only — backend unchanged, `set("accent", …)` already validates via `is_hex_color`):**
- **rs/app/ui/app.js**: new `ACCENTS` constant next to `WALLS` — 8 swatches: Periwinkle `#9db4ff` (default), Sky `#7dd3fc`, Teal `#5eead4`, Mint `#34d399`, Amber `#fbbf24`, Rose `#fb7185`, Orchid `#c084fc`, Ice `#e2e8f0`. Appearance panel gains a `.accents` row above the accent setting: clicking a swatch sends `set('accent', hex)`; the active one is highlighted; a rainbow-gradient "Custom" swatch (active when the current accent matches no preset) opens the existing color input.
- **rs/app/ui/app.css**: `.accents` flex row, 26 px round swatches, `.on` highlight, conic-gradient custom swatch.
- **rs/app/ui/common.js**: DE translations for the 8 names + 'Custom' → 'Eigene Farbe'.
- Push state already propagates `settings.accent` to `--accent` in app.js and bar.js.

**Test steps:** debug build → Settings → Appearance: 8 swatches under the wallpaper grid; click Sky → Go button/site tiles/search focus turn sky blue everywhere (tab bar too); reload keeps it. Pick a custom color with the picker → Custom swatch lights up, presets unlight. Switch to German → swatch tooltips show the German names.

## Task 9 — Wallpapers ✅ built, not tested in app
**Feature:** nature + anime wallpapers beyond the original four.

**Changes (UI only):**
- **rs/app/ui/wall.js**: two new scenes in `SCENES`, drawn entirely in code on the same 1600×900 stage as the existing four:
  - **meadow** (nature) — dawn sky, sun glow, two mountain ridges, lake with drifting clouds reflected shimmer + sun path, meadow hills with 90 flower dots, animated: 2 drifting clouds, lake shimmer, 3 birds, warm pollen particles.
  - **festival** (anime) — summer festival night: town silhouette with lit windows, torii gate, two catenary lantern strings with 8 flickering lanterns each, 6 looping firework bursts (42 particles, ease-out expansion + gravity droop + launch flash), 34 rising embers, the girl on the right watching. New particle pools `bursts`/`embers`/`pollen` via the existing `drift()` seeds.
- **rs/app/ui/app.js**: `WALLS` gains `['meadow','Mountain meadow']` and `['festival','Summer festival']` (tiles/thumbnails/`wall.show` fall-out is automatic).
- **rs/app/ui/common.js**: DE translations 'Mountain meadow'→'Bergwiese', 'Summer festival'→'Sommernachtsfest'.
- Syntax-checked wall.js with `node -e "new Function(...)"` → OK.

**Sources / licensing:** all six built-in wallpapers (starfall, sakura, rain, sea, meadow, festival) are drawn procedurally in `rs/app/ui/wall.js` — Yozora's own code, no third-party art and no license files needed. The only file-based wallpaper is "custom", which is the user's own file picked via Settings → Wallpaper (copied to `<profile>/Wallpapers`, task 5). No downloads or free-license assets were added.

**Test steps:** debug build → Settings → Appearance: six wallpaper tiles (thumbnails render the scenes) + custom; pick Mountain meadow and Summer festival → home background shows the scenes, animation toggle animates clouds/shimmer/birds and lanterns/fireworks/embers respectively; reload keeps the choice; German UI shows Bergwiese/Sommernachtsfest.

## Task 11 — Animations (reduce motion) ✅ committed

`prefers-reduced-motion` (Windows Settings → Accessibility → Animation effects) is now respected everywhere:

- **common.js (rs + source copies):** new `reducedMotion()` helper — checks `matchMedia('(prefers-reduced-motion: reduce)')`.
- **wall.js (rs + source copies):** `Wallpaper.run()` — when reduced motion is on, it draws one static frame (`this.draw()`) and returns instead of starting the rAF loop. Scenes stay fully visible; only the animation stops.
- **app.css (rs + source copies):** `@media (prefers-reduced-motion: reduce){*{animation:none!important;transition:none!important}}` — kills button hovers, panel slide-ins, toasts.

C# mirror updated too, so both UI trees stay identical.

**Build:** cached-clean build, 7 test suites ok (importer now 2 tests).

**How I test:** Windows Settings → Accessibility → Visual effects → Animation effects **Off** → restart Yozora → wallpaper shows a static frame, buttons/panels open with no slide, no toast animation. Back On → animations return.

## Task 10 — Logo ✅ committed

Original night-sky logo, drawn for this project (no third-party assets):

- **rs/app/ui/logo.svg** — 256×256 badge: deep indigo sky disc (gradient #3d4f9e→#1c2456→#0c1130), warm crescent moon (disc minus offset disc) with soft glow, nine scattered stars, one four-point sparkle star.
- **rs/app/assets/make_logo.py** — stdlib-only rasterizer (same design constants) producing a multi-size Windows icon (16/24/32/48/64/128/256, 32bpp BGRA) + 256px PNG preview. No Python on this machine, so it was ported 1:1 to **make_logo.js** (Node, stdlib only) and the .ico/.png were generated with that; both scripts kept.
- **rs/app/ui/logo.ico** — generated icon, shipped next to the UI files.
- **main.rs `set_window_icon()`** — after `CreateWindowExW`: `LoadImageW(..., LR_LOADFROMFILE | LR_DEFAULTSIZE)` from the ui folder (fallback: exe dir), then `WM_SETICON` for ICON_SMALL + ICON_BIG, then `DestroyIcon`. Title bar and taskbar show the logo (same approach as C#'s `Icon.ExtractAssociatedIcon`, minus the exe resource).

**Build:** clean build, 17 tests pass (7+8+2).

**How I test:** launch Yozora → night-sky crescent icon in title bar + taskbar; hover the taskbar button → large icon is the logo.

## Task 12 — WebView2 extensions

*(see next section when done)*
