# Yozora — AI Handoff (updated 2026-12-27, post Phase-2 recon)

## What Yozora is
A Windows desktop browser: privacy-focused, WebView2-rendered, anime-wallpaper new-tab UI.
Originally written in **C# / WinForms** targeting .NET Framework 2.0 (Mono-built release lives in `Yozora/`).
We are porting it to a **Rust workspace** (`rs/`) while preserving every existing feature, asset, and the live profile's data format.

## Where we are (verify, don't trust — audit first)
- Root: `C:\Users\moham\Downloads\Yozora`
  - `README.txt`, this file
  - `source/` — C# sources (`src/*.cs`, `ui/*.{html,css,js}`, `filters/`, `tests/`) + Mono-built release copy in `Yozora/`
  - `rs/` — Rust workspace (Phase 1 complete; Phase 2 scaffolding started)
  - `.git`; `%LOCALAPPDATA%\Yozora\data.backup-2026-12-27.json` — profile backup
- Git log:
  - `7d7cd28` Baseline snapshot (C# source + release, pre-modification)
  - `43eee70` Phase 0: native Windows test run **55/55**, `Fixture.cs` replaces `fixture.py`
  - `e610a53` Phase 1: Rust workspace core/adblock/importer/app, all tests green
  - `2834c6f` Handoff doc update (post-Phase-1)

### Verified state right now
- `cd rs && cargo test --workspace` → **core 8/8, adblock 4/4 (incl. real filter lists), importer 1/1 — ALL GREEN**
- Native C# reference suite: `MSYS_NO_PATHCONV=1 cmd /c 'C:\Users\moham\Downloads\Yozora\source\tests\run.cmd'` → 55/55
- Rust toolchain: cargo/rustc **1.101.0**, host `x86_64-pc-windows-msvc`, VS 2022 Build Tools, WebView2 Runtime 159.0.4402.78 installed
- No Python on the machine (only Store alias) — everything must be Rust/C#

### Uncommitted work-in-progress at time of writing (commit or re-do; it's just deps)
- `rs/app/Cargo.toml` + `rs/Cargo.lock`: added **webview2-com 0.39.1** and **windows 0.62.x** with features
  `Win32_Foundation, Win32_System_Com, Win32_UI_WindowsAndMessaging, Win32_Graphics_Dwm, Win32_Globalization, Win32_UI_HiDpi, Win32_System_Threading`.
- **Why these versions:** webview2-com 0.39.1 depends on windows 0.62.x — same ABI types flow through both crates (no duplicate `windows` version in the tree). Verified via Cargo.lock.
- `rs/app/src/main.rs` is still the Phase-1 stub (5 lines). **Nothing else was written yet** — recon only.

## Rust workspace layout (`rs/`)
```
rs/Cargo.toml        [workspace] members = core, adblock, importer, app
rs/core      yozora-core    Nav parsing (InternalHost "yozora.invalid", MediaHost), Store: data.json load/save
                             with camelCase serde renames matching C# JavaScriptSerializer output, corrupt-file
                             recovery to data.json.broken-<ms>. NOTE: nav.rs has resolve/allowed/is_plain_http/to_https;
                             store.rs has Data/Settings/Link/Group/Saved + Visit/Toggle.
rs/adblock   yozora-adblock Rule/Page/Skip option parser + matcher (port of Blocker.cs); tests against real lists
                             (148537 rules parse in ~460 ms). Exposes ShouldBlock/Css/Rules — check lib.rs for exact API.
rs/importer  yozora-importer Brave/Chrome/Edge/Vivaldi/Firefox bookmark+history import via rusqlite (bundled);
                             copies DB (+wal/-journal) to temp dir first; BoxResult<T> = Result<T, Box<dyn Error>>.
                             Has Find() + Read() + Merge() equivalents — check lib.rs.
rs/app       yozora-app     STUB main.rs. THIS IS THE NEXT BIG PIECE (Phase 2). Deps now wired (see above).
```

## The JS↔host message protocol (read all four files before porting)
Sources: `source/src/MainForm.cs` + `Commands.cs` (+ partials in `Features.cs`, `Protection.cs`) and
`source/ui/bar.js`, `app.js`, `common.js`. Summary of what was verified by reading them:

- **Two internal trusted WebViews**, both with profile name `"interface"` sharing user-data folder `<profile>/Web`:
  - `bar.html` docked top, height `(int)(90 * dpiScale)`; `app.html` fills the rest.
  - Virtual-host mappings on BOTH: `yozora.invalid` → exe-dir `ui/`, `media.yozora.invalid` → `<profile>/Wallpapers`, access kind **DenyCors**.
  - Internal pages hard-navigate-locked to `https://yozora.invalid/<file>` (NavigationStarting cancels anything not starting with the home URL); NewWindowRequested handled; PermissionRequested → Deny; devtools/context menu/statusbar/zoom/host objects off.
- **JS → host:** `send(c, a='', b='')` posts `{c: command, a: str(a), b: str(b)}` via `window.chrome.webview.postMessage`. Host reads `e.WebMessageAsJson`, extracts c/a/b as strings (anything missing → ""). Commands are dispatched *after* the event returns (`BeginInvoke`) because some open menus/dialogs.
- **Host → JS:** tagged JSON via `PostWebMessageAsJson`:
  - to bar: `{t:"state", lang, accent, tabs[], active, url, isPrivate, loading, canBack, canForward, bookmarked, secure, web, suggestions[], adblock, shielded, blocked}` and `{t:"focus"}`, `{t:"toast", text}`.
  - tab list entries: `{id, title (home→""), url (home→""), isPrivate, pinned, loading, icon ("data:image/png;base64," or ""), audio, muted}`.
  - to app: `{t:"data", view (panel name or "home"), isPrivate, settings, bookmarks[], history[], sources[], importing, importResult, rules, updating, reading[], shortcuts[], groups[], notes, tabs[], blocked, startup}` — lists are only filled for their panel (`bookmarks`/`history`), others sent empty.
  - app.js sends: ready, go, open (b="new" = new tab), leave, select/close/move/tabmenu by id, set(key,value) [value is String(bool)/string], star, delBookmark/delHistory/clearHistory, addShortcut(name,url)/delShortcut, notes(text), saveGroup/openGroup/delGroup, readLater/toggleRead/delReading, mini, panel(name), action(name), import(sourceName, "bookmarks,history"), pickWallpaper, clearData, shield, updateFilters, startup("True"/"false").
- **Command dispatch** (`Commands.cs::Command`) also handles: ready (per-webview barReady/appReady flags then PushState/PushApp), back/forward/reload/home, menu/tabmenu (WinForms ContextMenuStrip — port to TrackPopupMenu or a JS context menu; note `tabmenu` comes from the bar page).
- **Keyboard** (`OnKey`, attached to every WebView2 KeyDown): Ctrl+T/N/W/L/K/D/H/O(+shift)/R/Tab/+/-/0..9, Alt+arrows/Home, F5, Escape (close panel), plus FeatureKeys Ctrl+Shift+P/A/B and plain M. Port via WM_KEYDOWN in the window proc + `TryAcceleratorKey` or per-webview AcceleratorKeyPressed handler — decide when porting; simplest is window-level WM_KEYDOWN with focus tracking.
- **Site tabs** (untrusted): profiles `"sites"`/`"private"` (`IsInPrivateModeEnabled` for private), web messaging OFF, host objects off, password autosave = `settings.savePasswords && !isPrivate`, general autofill off, strict tracking prevention, PermissionRequested→Deny, AllowExternalDrop=true. Events: NavigationStarting (Guard: Nav.Allowed + httpsOnly upgrade with loop-breaker via `t.upgraded`), SourceChanged/DocumentTitleChanged → update tab + Changed(), HistoryChanged/IsDocumentPlayingAudioChanged/IsMutedChanged → PushState, NavigationCompleted → Visit() + loading=false, NewWindowRequested (user-initiated, MaxTabs, Nav.Allowed, deferral!), WindowCloseRequested, ContainsFullScreenElementChanged (borderless fullscreen), ProcessFailed, LaunchingExternalUriScheme → cancel+toast.
- **Shield** (`Protection.cs::Shield`): AddWebResourceRequestedFilter("*", All) + WebResourceRequested → Blocker.ShouldBlock(uri, pageHost, KindFor(context)) → 403 response via `Environment.CreateWebResourceResponse`; DOMContentLoaded → inject `Css(pageHost)` via adoptedStyleSheets + YouTube ad-skip script for youtube.com; FaviconChanged → base64 PNG icon (<100 KB) into tab.icon.
- **Session quirk (IMPORTANT for Phase 2):** C# `Persist()` writes only `{url,title,pinned}` per non-private, visited tab — **active-tab index and window bounds are NOT persisted anywhere in the original**. The handoff's "real session restore" must add them as *additive* camelCase keys (e.g. `"active":<tabIndex>` on Data or a `window:{x,y,w,h}` object) so old profiles still parse (`#[serde(default)]` everywhere).

## Key constants & formats (must not drift)
- `MaxTabs = 32`, `BarHeight = 90`, `MaxHistory = 5000`, importer LIMIT=5000, top-sites LIMIT 60, shortcuts cap **8**, closed-tabs ring cap **12**, notes max 100000 chars, name max 30
- Internal host `yozora.invalid`; media host `media.yozora.invalid`
- Data file: `%LOCALAPPDATA%\Yozora\data.json`, camelCase keys (JavaScriptSerializer compat). Live profile settings: `{lang:"en", engine:"google", wallpaper:"rain", accent:"#9db4ff", motion/httpsOnly/history/restore/rememberClosed:true, autoMini:false}`; 7 history entries; bookmarks/reading/shortcuts/groups/session currently empty; `notes:""`. Folder also has `Wallpapers/` and `Web/`.
- Chromium epoch: `t/1000 - 11_644_473_600_000`; Firefox: `t/1000`
- Filter lists: easylist.txt / easyprivacy.txt / easylistgermany.txt from easylist.to, stored `<profile>/Filters/<name>` (fallback exe-dir `filters/`); update validates first line starts `[Adblock` and size ≥ 20000 bytes; 60 s download timeout.
- Mutex: `Local\YozoraBrowser`; startup registry: HKCU `Software\Microsoft\Windows\CurrentVersion\Run`, value `"Yozora"`.
- DWM: attr 20 = dark mode (1); Win11 caption color attr 35 = `0x00BBGGRR` of toolbar colour (`0x00200f0d` ≈ RGB(14,16,32) → note the C# writes it little-endian-ish; verify visually).
- Window: default 1200×780 × dpiScale, min 640×420 × dpiScale, centered; background #0E1020.

## webview2-com API notes (verified from crate source this session)
- Crate = thin facade over `webview2loader` DLL exports + generated vtables (`webview2_com_sys`). Everything is `unsafe`.
- Env creation: `CreateCoreWebView2EnvironmentWithOptions(browserExeFolder: PCWSTR, userDataFolder: PCWSTR, options: *mut c_void, handler)` from the sys crate (re-exported via `webview2_com::Microsoft`? — it's in `webview2-com-sys`; link! macro). Completion handlers: `XxxCompletedHandler::create(Box::new(move |hr, value| ...))` or `::wait_for_async_operation(...)` which pumps the message loop for you (see crate example `examples/sample.rs` — read it, it's the canonical pattern incl. controller creation + SetBounds + event add).
- Controllers with profiles: `env.CreateCoreWebView2ControllerOptions()` → `opts.SetProfileName(w!("interface"))` (+ `SetIsInPrivateModeEnabled(true)` for private site tabs) → `env10.CreateCoreWebView2ControllerWithOptions(parent, opts, handler)`.
- Events: `core.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |sender, args| ...)), &mut token)`. Available wrapped handlers include NavigationStarting/Completed, SourceChanged, DocumentTitleChanged, HistoryChanged, DOMContentLoaded, WebMessageReceived (args.WebMessageAsJson → PWSTR), PermissionRequested, NewWindowRequested (has GetDeferral on args), WindowCloseRequested, ContainsFullScreenElementChanged, ProcessFailed, LaunchingExternalUriScheme, FaviconChanged, WebResourceRequested, IsDocumentPlayingAudioChanged, IsMutedChanged.
- `SetVirtualHostNameToFolderMapping(host, folder, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS)` on ICoreWebView2.
- Settings flags: AreDevToolsEnabled/AreDefaultContextMenusEnabled/IsStatusBarEnabled/IsZoomControlEnabled/AreHostObjectsAllowed/IsWebMessageEnabled/IsPasswordAutosaveEnabled/IsGeneralAutofillEnabled — all `Set*` on `core.Settings()?`.
- Tracking prevention: `core.Profile()?.SetPreferredTrackingPreventionLevel(Strict)`.
- Threading model: **everything UI-thread**; callbacks arrive via PostMessage. Use the sample's mpsc + WM_APP kick pattern, or just run a plain GetMessage loop and keep App state in one place (Rc/RefCell is fine — single thread).

## Phase 2 plan (in priority order; recon done, coding not started)
1. **Scaffold `rs/app`** (next action): raw Win32 window class + WndProc + message loop (study `webview2-com/examples/sample.rs` for the exact boilerplate: CoInitializeEx STA, SetProcessDpiAwareness(PER_MONITOR), RegisterClassW/CreateWindowExW, WM_SIZE→controller.SetBounds, WM_DESTROY cleanup). One shared environment with user-data `<profile>/Web`. Two internal webviews (bar top / app fill) via CreateCoreWebView2ControllerWithOptions + profile "interface". Virtual-host mappings. Bridge: `add_WebMessageReceived` → parse `{c,a,b}`; host→JS PostWebMessageAsJson. **Echo test first**: bar.js sends `ready`, host replies with a toast/state stub, confirm both directions render before porting real logic. DWM dark titlebar + caption colour. Mutex Local\YozoraBrowser. UI folder resolution: exe-dir `ui/` (copy or reference `source/ui`; decide embed vs disk — recommend keeping `rs/app/ui` copied from source/ui for now and mapping that).
2. **Port MainForm behavior**: Tab struct {id,url,title,is_private,pinned,home,loading,view,upgraded,navigating,page_host,icon,blocked}, Add/NewTab/Select/Show/CloseTab/Cycle/Open, Guard (httpsOnly upgrade loop-breaker), Persist + save timer (1500 ms debounce via WM_TIMER or PeekMessage timeout), RestoreSession.
3. **Real session restore**: persist tab order + active index + pinned flags + window bounds/state; additive camelCase keys only (`#[serde(default)]`); test against a populated profile.
4. **Filter lists + shield allowlist**: port Blocker.cs loading (lists already parsed in yozora-adblock — wire file loading), WebResourceRequested blocking, DOMContentLoaded CSS injection + YouTube script, ToggleShield → settings.allowAds, UpdateFilters download+validate, count badge via state push.
5. **Importer UI**: `sources` list from yozora-importer Find(), RunImport on thread with importing/importResult flags pushed in app data; Merge() shortcut filling (cap 8).
6. **Commands layer**: full Command() dispatch incl. menus (TrackPopupMenu), keyboard shortcuts, zoom (CoreWebView2Controller ZoomFactor? or controller SetZoomFactor — check), star/bookmark confirm dialog, PickWallpaper file dialog + copy to Wallpapers/custom-<ms><ext> with old-file cleanup, ClearData flow, startup registry toggle, mini player via CallDevToolsProtocolMethodAsync Runtime.evaluate PiP.

## Rules of engagement
- **Audit actual files before acting** — the handoff is a claim, not proof. Read the C# file you're porting *and* its JS counterpart.
- Port; don't rewrite from scratch. Preserve features/compat even when simplifying code structure.
- Reuse the live `%LOCALAPPDATA%\Yozora` profile and its `data.json` schema (explicit camelCase serde renames).
- Commit to git after each meaningful milestone.

## Environment gotchas (Git-Bash on Windows)
- Path mangling bites: run builds with `MSYS_NO_PATHCONV=1 cmd /c '...'`.
- C# framework `csc.exe` is **C# 5** only; raw strings containing `"#` need `r##"..."##`.
- sqlite P/Invoke flags `6`; INSERT steps return `101`; `winsqlite3.dll` like Import.cs.
- `regex` crate needs `.chars()` for char iteration (not byte indices).
- webview2-com events give you `Option<ICoreWebView2...EventArgs>`; message JSON comes as PWSTR — free with CoTaskMemFree or use the crate's `CoTaskMemPWSTR` helper.

## Known deferred items
- `source/tests/pages.py` headless render checks (no Python) — low priority, maybe Rust equivalent later.
- `source/build.sh` Mono cross-compile untested here; native path is `build.cmd`.
- Dark ContextMenuStrip styling (`DarkMenu`) only matters if you port WinForms-style menus; TrackPopupMenu will be default-styled unless owner-drawn — acceptable simplification unless told otherwise (handoff says preserve features, so at minimum keep the same items).

## Useful commands
```bash
cd rs && cargo test --workspace          # expect: 8 + 4 + 1 green (+ app when it has tests)
MSYS_NO_PATHCONV=1 cmd /c 'C:\Users\moham\Downloads\Yozora\source\tests\run.cmd'   # C# suite, 55/55
cargo build -p yozora-app                # once code exists; run rs/target/debug/yozora.exe from Git-Bash
git log --oneline                        # history above
```

## First actions for the next AI
1. `git status` (expect the two dirty dep files) + `cargo test --workspace` to confirm green baseline. Commit the deps or carry them into the scaffold commit.
2. Read `~/.cargo/registry/src/index.crates.io-*/webview2-com-0.39.1/examples/sample.rs` — it is the working template for env/controller creation, event registration, and the message loop. Also skim its `src/callback.rs`.
3. Re-skim `source/src/MainForm.cs` (InitInternal/CreateView/Guard/Show/Persist) + `Commands.cs` (Command switch, PushState/PushApp shapes — copy the JSON field names verbatim from the anonymous objects).
4. Scaffold: window → env → bar+app webviews → mappings → bridge echo (`send('ready')` in both pages already exists; host answers with `{t:"toast",text:"echo"}` or a minimal state) → verify visually → **commit**.
5. Then work the Phase 2 list above in order, one commit per feature.
