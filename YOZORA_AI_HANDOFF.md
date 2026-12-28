# Yozora — AI Handoff (updated 2026-12-28, post Phase-2 scaffold session #3)

## Where we are right now (session #3 snapshot — audit anyway)
**The Phase-2 scaffold EXISTS and RUNS.** `rs/app/src/main.rs` (~795 lines) implements the design below:
window class `YozoraMain` + child pane class `YozoraPane`, two panes repositioned on WM_SIZE, shared env at `<profile>/Web`, bar+app controllers with profile `"interface"`, both virtual-host mappings (DenyCors), settings-off/nav-lock/deny-permissions wiring, WebMessageReceived bridge → WM_APP deferred dispatch via PostThreadMessageW, DWM attrs 20+35, mutex `Local\YozoraBrowser`. `rs/app/ui/` is a verified-identical copy of `source/ui/`.

**Runtime state (verified via YOZORA_DEBUG log this session):**
```
MAPPING ui=…\rs\app\ui media=…\Yozora\Wallpapers r1=Ok(()) r2=Ok(())
NAVIGATE bar.html -> https://yozora.invalid/bar.html result=Ok(())
NAVIGATE app.html -> https://yozora.invalid/app.html result=Ok(())
MSG from_bar=true:  {"c":"ready","a":"","b":""}
MSG from_bar=false: {"c":"ready","a":"","b":""}
```
Both webviews load and post `ready`; taskkill exits cleanly (empty stderr, no panic). Window found via EnumWindows+GetClassNameW (`FindWindowW` returns 0): class `YozoraMain`, title `Yozora`, client 1200×780.

**Uncommitted right now:** `M rs/app/Cargo.toml`, `M rs/app/src/main.rs`, `?? rs/app/ui/`. HEAD = `ef3d52d`. Build clean except one cosmetic warning (`fn Gdi_DWM_ATTR` snake_case, ~main.rs:385).

**Bug found & fixed this session — the `set_wstr` UB panic:** old code did
`copy_nonoverlapping(s.as_ptr().cast::<u16>(), dst.cast(), s.len())` — a *byte* pointer cast to u16 (alignment precondition violation) copying the UTF-8 **byte** length as a u16 element count. It panicked with `unsafe precondition(s) violated: ptr::copy_nonoverlapping …` at main.rs:59 whenever the already-running MessageBox path ran. Fix (in place now): encode to `Vec<u16>` via `encode_utf16()`, copy `units.len()` elements from the aligned Vec, NUL-terminate at `units.len()`. `wstr()`'s `(len+1)*2` allocation is always sufficient since utf16_len ≤ byte len. **Keep this trio (`wstr`/`set_wstr`/`free_wstr`) as THE marshalling primitive everywhere.**

**Open items / next eyes:**
- Panes looked blank/unrendered in screenshots (bar+app both dark). Could be a screenshot artifact or real — first thing to check visually; state pushes are still stubs, so bar.js may need the full default-state keys.
- The mutex branch was hit during one capture run (backtrace frame main.rs:143 = already-running MessageBox) even after taskkill — handle is never closed and a stale instance may have survived. Always `taskkill //F //IM yozora.exe` before launching; if the box appears on a fresh launch, investigate CreateMutexW/GetLastError ordering.
- Debug telemetry only works via `YOZORA_DEBUG=1` → `%TEMP%\yozora-debug.log`; keep it and read it in a **separate** bash call (see shell recipe).

## What Yozora is
A Windows desktop browser: privacy-focused, WebView2-rendered, anime-wallpaper new-tab UI.
Originally written in **C# / WinForms** targeting .NET Framework 2.0 (Mono-built release lives in `Yozora/`).
We are porting it to a **Rust workspace** (`rs/`) while preserving every existing feature, asset, and the live profile's data format.

## Where we are right now (re-verified this session, don't trust — audit anyway)
- Root: `C:\Users\moham\Downloads\Yozora`
  - `README.txt`, this file
  - `source/` — C# sources (`src/*.cs`: Program/MainForm/Commands/Features/Protection/Blocker/Import/Nav/Store, 1846 lines total) + `ui/*.{html,css,js}` (app.css/html/js, bar.css/html/js, common.js, wall.js), `filters/`, `tests/`
  - `rs/` — Rust workspace; `Yozora/` — Mono-built release copy
- Git: HEAD = **ef3d52d** "Handoff: session-2 recon findings"; working tree dirty with the uncommitted scaffold (see snapshot above)
- `cd rs && cargo test --workspace` → **core 8/8, adblock 4/4, importer 1/1 — ALL GREEN**
- Toolchain: cargo/rustc 1.101.0, host x86_64-pc-windows-msvc, VS 2022 Build Tools, WebView2 Runtime 159.0.4402.78 installed
- Profile dirs already created by the scaffold: `%LOCALAPPDATA%\Yozora\Web\EBWebView\WV2Profile_interface` (+ `_sites`)
- `rs/app/Cargo.toml` windows features now include Win32_System_LibraryLoader, Win32_Graphics_Gdi, Win32_UI_Input_KeyboardAndMouse on top of the session-2 list; **Win32_System_Registry still missing** (commands layer)

### What session #2 audited against actual files (all confirmed)
- Read `webview2-com 0.39.1/examples/sample.rs` in full — canonical env/controller/message-loop template (details under "Scaffold design").
- Re-read all of MainForm.cs, Commands.cs, Protection.cs, Features.cs, Program.cs; grep-checked bar.js/app.js/common.js ready+send usage; read rs/core store.rs/nav.rs APIs.
- Verified every webview2-com-sys 0.39.1 signature needed (line numbers in `~/.cargo/registry/src/index.crates.io-*/webview2-com-sys-0.39.1/src/bindings.rs`):
  - `CreateCoreWebView2EnvironmentWithOptions(browserExeFolder: P0, userDataFolder: P1, options: Param<ICoreWebView2EnvironmentOptions>, handler)` — top-level fn in the `Microsoft::Web::WebView2::Win32` module (re-exported by webview2-com as `webview2_com::Microsoft`). All four take `.param()`.
  - `ICoreWebView2Environment10::CreateCoreWebView2ControllerOptions()` → `ICoreWebView2ControllerOptions`; `SetProfileName(PCWSTR)` (:10416), `SetIsInPrivateModeEnabled(bool)` (:10440).
  - `CreateCoreWebView2ControllerWithOptions(parentwindow: HWND /*plain, NOT Param*/, options: P1, handler: P2)` (:14709) — lives on the Environment **10** interface; downcast via `.Cast::<ICoreWebView2Environment10>()` or check what windows-rs gives you.
  - `COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS` const (:361); `SetVirtualHostNameToFolderMapping(host, folder, kind)` on ICoreWebView2 (:43060).
  - NavStartingEventArgs: `Uri(*mut PWSTR)`, `SetCancel(bool)`, `IsRedirected()`; NavigationCompletedEventArgs: `IsSuccess(*mut BOOL)` (:23696).
  - NewWindowRequestedEventArgs: `Uri`, `SetHandled(bool)`, `Handled`, `IsUserInitiated()`, `GetDeferral()`, **`SetNewWindow(P0)` takes the ICoreWebView2 (the CoreWebView2 itself, not the controller)** (:24596 block).
  - PermissionRequestedEventArgs: `Uri`, `PermissionKind`, `State/SetState`; const `COREWEBVIEW2_PERMISSION_STATE_DENY` at sys bindings.rs **:605**.
  - ICoreWebView2: `Source(*mut PWSTR)` (:1032), `DocumentTitle(*mut PWSTR)` (:1592), `PostWebMessageAsJson<P0: Param<PCWSTR>>` (:1402), `add_WebMessageReceived(&handler, &mut token)` (:1429), `CanGoBack/CanGoForward(*mut BOOL)` (:1485).
  - `IsDocumentPlayingAudio(*mut BOOL)` (:43813), `IsMuted` getter/setter (*mut BOOL) (:43766); profile: `SetPreferredTrackingPreventionLevel(level)` (:31981), const `..._STRICT` (:882).
  - **Linking:** webview2-com-sys uses `link!(name="WebView2LoaderStatic", kind="static")` on msvc targets — static link, no WebView2Loader.dll needed at runtime. The loader entry points come from the installed Edge Runtime via the sys crate's own dlopen-free export table (works out of the box; sample.rs proves it).
  - Handler wrappers: `webview2_com::*EventHandler::create(Box::new(move |sender, args| ...))` and `XxxCompletedHandler::wait_for_async_operation(begin, complete)` — see callback.rs (:85–370 lists every wrapped handler type incl. WebMessageReceived, NewWindowRequested, PermissionRequested, NavigationStarting/Completed, SourceChanged, DocumentTitleChanged, HistoryChanged, DOMContentLoaded, WebResourceRequested, WindowCloseRequested, ContainsFullScreenElementChanged, ProcessFailed, IsDocumentPlayingAudioChanged, IsMutedChanged).
  - `CoTaskMemPWSTR` (pwstr.rs): RAII PWSTR; `.to_string()`, and for host→JS: build from `&str`, then `*guard.as_ref().as_pcwstr()` gives the PCWSTR to pass.
- **windows crate gap found:** app Cargo.toml features do NOT yet include `Win32_System_Registry` — needed later for StartupEnabled/SetStartup (RegGetValueW/RegCreateKeyExW exist in windows 0.62.2, verified). Add it when porting the commands layer (or now with scaffold).
- **Discrepancy vs old handoff:** filter list file name is **`easylist-germany.txt`** (Protection.cs `Lists` array), URL `https://easylist.to/easylistgermany/easylistgermany.txt`. Old doc said "easylistgermany.txt" for the stored filename — use the .cs truth.
- Program.cs startup sequence: mutex `Local\YozoraBrowser` (`createdNew` out; if not first → MessageBox "Yozora is already running." + exit); then `CoreWebView2Environment.GetAvailableBrowserVersionString()` probe with error MessageBox on failure; profile folder = `%LOCALAPPDATA%\Yozora`.
- rs/core API surface: `nav::{allowed, is_plain_http, resolve, to_https}` + consts INTERNAL_HOST/MEDIA_HOST + engines(); `store::{Data, Settings (camelCase serde renames verified), Link{title,url,time,read}, Group{name,pages}, Saved{url,title,pinned}, Store::open(folder) → data/folder/save/visit/toggle, now()}`. Data has NO active-index/window-bounds field yet — that's the additive-keys work in Phase 2 step 3 (`#[serde(default)]` everywhere already).

## Rust workspace layout (`rs/`)
```
rs/Cargo.toml        [workspace] members = core, adblock, importer, app
rs/core      yozora-core    nav + store (see above; all green)
rs/adblock   yozora-adblock Rule/Page/Skip parser + matcher (port of Blocker.cs); ShouldBlock(uri, pageHost, Kind)/Css(pageHost)/Rules count; 148537 rules parse ~460 ms
rs/importer  yozora-importer Brave/Chrome/Edge/Vivaldi/Firefox via rusqlite bundled; copies DB(+wal/-journal) to temp first; Find()/Read()/Merge(); BoxResult<T>
rs/app       yozora-app     STUB main.rs. Deps: serde_json, webview2-com 0.39, windows 0.62 (features Win32_Foundation/Win32_System_Com/Win32_UI_WindowsAndMessaging/Win32_Graphics_Dwm/Win32_Globalization/Win32_UI_HiDpi/Win32_System_Threading; ADD Win32_System_Registry when needed), yozora-core path dep. bin name "yozora".
```

## Scaffold design (worked out this session — build exactly this)
Single-threaded, no mpsc plumbing: plain `GetMessageW` loop + WndProc; App state in one `Box<App>` hung off GWLP_USERDATA like sample.rs's set/get_window_webview. WebView2 callbacks arrive via PostMessage on the UI thread anyway, so Rc/RefCell is safe and simplest.

1. **Startup (main):** CoInitializeEx STA → SetProcessDpiAwareness(PER_MONITOR) → mutex `Local\YozoraBrowser` (CreateMutexW + GetLastError()==ERROR_ALREADY_EXISTS; if exists → MessageBoxW "already running" like Program.cs, or just exit — match C# with a message box) → dpi scale via GetDpiForWindow/96.0 → Store::open(%LOCALAPPDATA%\Yozora) → dirs: `<profile>/Web`, `<profile>/Wallpapers` (create), ui folder = exe-dir `ui/` (**copy source/ui → rs/app/ui and commit it**; map that).
2. **Window:** RegisterClassW + CreateWindowExW(WS_OVERLAPPEDWINDOW, title "Yozora", bg #0E1020 via WNDCLASS hbrBackground or WM_ERASEBKGND), 1200×780×scale centered, min 640×420×scale. DWM: attr 20 = 1 (dark), attr 35 = caption color — C# writes `int 0x00200f0d` raw; verify visually on Win11 (RGB(13,15,32) vs toolbar #0E1020-ish). **Two child HWND panes** (`bar_pane`, `app_pane`) parented to the main window — mirrors WinForms docking and gives clean focus routing: bar pane rect = client top strip of height `(90*scale) as i32`, app pane fills the rest; reposition both + SetBounds each controller on WM_SIZE. (Alternative single-parent with two controller bounds also works via SetIsVisible, but child panes are closer to the C# and make keyboard focus trivial.)
3. **Environment:** one shared env, `CreateCoreWebView2EnvironmentWithOptions(None, PCWSTR(<profile>/Web), None-options, handler)`; use sample.rs's mpsc + wait_for_async_operation pattern once per async op (env create, then each controller).
4. **Controllers with profiles:** `env.Cast::<ICoreWebView2Environment10>()` → CreateCoreWebView2ControllerOptions → SetProfileName("interface") for bar+app; site tabs later use "sites"/"private" (+SetIsInPrivateModeEnabled(true)). CreateCoreWebView2ControllerWithOptions(pane HWND, opts, handler) → controller.CoreWebView2() → SetBounds(client rect of pane)/SetIsVisible(true).
5. **Internal page setup (port InitInternal):** both mappings DenyCors (`yozora.invalid`→ui/, `media.yozora.invalid`→Wallpapers/); settings off: DevTools, DefaultContextMenus, StatusBar, ZoomControl, HostObjects; NavigationStarting cancel unless Uri starts with `https://yozora.invalid/`; NewWindowRequested → SetHandled(true); PermissionRequested → Deny state.
6. **Bridge:** add_WebMessageReceived per internal webview → args.WebMessageAsJson(&mut PWSTR) → CoTaskMemPWSTR → parse `{c,a,b}` (missing→"", non-string→stringified — C# Convert.ToString semantics; use serde_json Value and match String/Number/Bool/Null). Source check: message only honored if from `https://yozora.invalid/` page (scaffold can skip the source filter, keep for later). Dispatch **after** event returns → PostThreadMessageW(WM_APP) + queue of closures drained in loop before GetMessage (sample.rs run() pattern), because commands may open menus/dialogs.
7. **Host→JS:** `Post(webview, &Value)` = core.PostWebMessageAsJson(json string as PCWSTR). Scaffold stubs: on bar "ready" → push `{t:"toast", text:"host echo ok"}` + minimal `{t:"state",...}` (bar.js tolerates missing fields? — CHECK bar.js render() guards; if it crashes, fill all state keys with empty defaults); on app "ready" → PushApp stub. **Echo test = both pages load their virtual-host UI and the toast/state round-trip renders.**
8. **Message loop:** GetMessageW; WM_APP → drain closures; Translate/Dispatch; WndProc handles WM_SIZE (reposition panes + SetBounds), WM_CLOSE→DestroyWindow, WM_DESTROY→PostQuitMessage. Persist-on-close comes with step 2 of Phase 2.

## The JS↔host message protocol (verified against all four files)
- **Two internal trusted WebViews**, profile `"interface"`, shared user-data `<profile>/Web`; bar top `(int)(90*dpiScale)` px, app fills rest. Virtual hosts on both: `yozora.invalid`→exe-dir ui/, `media.yozora.invalid`→<profile>/Wallpapers, DenyCors. Internal pages hard-locked to home URL (NavigationStarting cancel).
- **JS → host:** `send(c,a='',b='')` posts `{c,a:String(a),b:String(b)}` via window.chrome.webview.postMessage; host reads WebMessageAsJson, extracts c/a/b as strings (missing→""). Dispatched after event returns (BeginInvoke in C#; WM_APP queue in Rust).
- **Host → JS:** tagged JSON: bar gets `{t:"state", lang, accent, tabs[], active(tab id), url, isPrivate, loading, canBack(panel||home||CanGoBack), canForward(web&&CanGoForward), bookmarked, secure(url starts "https:"), web, suggestions[](bookmarks+history.Take(150) dedup by url take 300; empty if private), adblock, shielded(adblock&&!allowAds.contains(pageHost)), blocked}` + `{t:"focus"}` + `{t:"toast",text}`. Tab entries: `{id,title(home→""),url(home→""),isPrivate,pinned,loading,icon("data:image/png;base64,"|""),audio,muted}`. App gets `{t:"data", view(panel|"home"), isPrivate, settings, bookmarks[](only if panel=="bookmarks"), history[](only if "history"), sources[](import panel only), importing, importResult, rules(blocker.Rules|0), updating, reading[], shortcuts[], groups[], notes, tabs[], blocked(blockedUrl), startup}`.
- **Command dispatch** (Commands.cs::Command): ready(barReady/appReady→PushState/PushApp), go(Nav.Resolve(a,s.engine); b=="new"), open, newtab/private(NewTab; bar focus + {t:"focus"}), select/close/move(fromId,toId)/tabmenu by id, menu(MainMenu), back(panel close → home flip → GoBack), forward, reload(loading→Stop+flag else Reload), home, panel(toggle), leave, star(private w/o bookmark asks YesNo MessageBox; Store.Toggle), delBookmark/delHistory/clearHistory, addShortcut(name,url→Resolve; cap 8)/delShortcut, set(key,value) [lang/engine/wallpaper/accent(regex ^#[0-9a-f]{6}$)/motion/httpsOnly/history/restore/rememberClosed(+closed.Clear on off)/autoMini/adblock/name(≤30 trim)/savePasswords(+live Settings update per tab)], clearData(YesNo; dispose all views, temp tab → Profile.ClearBrowsingDataAsync, history.Clear), pickWallpaper(FileDialog filter "Image or video|*.png;*.jpg;*.jpeg;*.webp;*.gif;*.mp4;*.webm"; ext allowlist; ≤300 MB; copy as custom-<ms><ext>; delete other custom-*; settings.customFile/wallpaper), import(name,"bookmarks,history"), shield(ToggleShield: !adblock→on+remove host; else remove-or-add to allowAds; Save+toast+Reload), updateFilters, startup("True"/"true")→registry Run key "Yozora", default→Feature(c,a,b).
- **Features.cs commands:** readLater(Store.Toggle reading; toast added/removed), delReading/toggleRead by url, notes(a≤100000 chars→Changed only, no Save), saveGroup(name: non-private non-home visited tabs→pages; replace same name)/openGroup(adds all Allowed pages home=false, Select first; MaxTabs check)/delGroup, mini(PiP via CallDevToolsProtocolMethodAsync Runtime.evaluate with userGesture:true returnByValue:true — JS finds playing video, requestPictureInPicture; toast if no "ok"), action(name: newtab/private/reopen/mini/readLater→ReadLater else ShowPanel).
- **Menus:** TabMenu(pin/unpin, Duplicate if !home&&url, Mute/Unmute if core, sep, Close, Close others) at Cursor.Position; MainMenu(New tab Ctrl+T, New private Ctrl+Shift+N, Reopen closed Ctrl+Shift+T, sep, Bookmarks, History, Import…, FeatureMenu items [Reading list, Save page for later Ctrl+Shift+B, Tab groups, Notes, Mini player, Commands and tabs Ctrl+Shift+P], sep, Settings). Port to TrackPopupMenu (default styling acceptable) or JS menu.
- **Keyboard** (OnKey on every webview KeyDown): Ctrl(+!Alt): T/N(+shift Reopen/NewPrivate)/W/L,K(bar focus+{t:"focus"})/D(star)/H(history panel)/O+shift(bookmarks)/R(reload)/Tab(±Cycle)/+/-(Zoom 1.1 factor, clamp 0.25–4, toast %)/-0..9(tab select; 9=last); else FeatureKey: +Shift P,A→commands panel, B→ReadLater; plain M→toggle mute. Alt+Left/Right/Home → back/forward/home. F5 reload. Escape closes panel (if panel open). All run via BeginInvoke after event; Handled+SuppressKeyPress.
- **Site tabs** (untrusted): profiles "sites"/"private", IsWebMessageEnabled=false, HostObjects off, PasswordAutosave=!isPrivate&&settings.savePasswords, GeneralAutofill off, Profile tracking Strict, PermissionRequested→Deny, AllowExternalDrop=true, Shield wiring. Events: NavigationStarting(Guard), LaunchingExternalUriScheme(cancel+toast "Links that open other programs are blocked."), SourceChanged(http-prefix → t.url+Changed), DocumentTitleChanged(t.title+Changed), HistoryChanged(PushState), NavigationCompleted(loading=false; success→upgraded=null + Visit if !private; Changed), IsDocumentPlayingAudio/IsMuted(PushState), NewWindowRequested(user-initiated, <MaxTabs, Nav.Allowed or about:blank; **GetDeferral then SetNewWindow(child core) then Select; deferral.Complete in finally**), WindowCloseRequested(BeginInvoke CloseTab), ContainsFullScreenElementChanged(if active → FullScreen borderless+screen bounds, bar hidden), ProcessFailed(toast).
- **Guard:** about:blank passes; !Nav.Allowed→cancel; httpsOnly && IsPlainHttp → cancel + ToHttps; if t.upgraded != secure → upgraded=secure, Navigate(secure); else blockedUrl=secure + ShowPanel("blocked"). Normal path: loading=true, navigating=uri, pageHost=Uri.Host, !IsRedirected→blocked=0/icon="", PushState.
- **Shield** (Protection.cs): AddWebResourceRequestedFilter("*", All); WebResourceRequested → skip if blocker null or !Shielded; skip Document whose Request.Uri==t.navigating; ShouldBlock(uri,pageHost,KindFor(context)) → Response = env.CreateWebResourceResponse(null,403,"Blocked","") + t.blocked++ + 400ms count timer→PushState. DOMContentLoaded → Css(pageHost) via adoptedStyleSheets ExecuteScriptAsync (JSON-serialize the css string!) + YouTube ad-skip script if pageHost==youtube.com||endswith(".youtube.com"). FaviconChanged → GetFaviconAsync(Png), <100 KB → base64 data URL into t.icon, PushState. KindFor: Script/Image/Stylesheet/Xhr+Fetch→Xhr/Document→Frame/Font/Media/Websocket/Ping/else Other (yozora-adblock Kind enum — check its lib.rs for exact names when wiring).

## Key constants & formats (must not drift)
- MaxTabs=32, BarHeight=90, MaxHistory=5000, importer LIMIT 5000, top-sites 60, shortcuts cap **8**, closed ring cap **12**, notes ≤100000, name ≤30, wallpaper file ≤300 MB
- Internal host `yozora.invalid`; media host `media.yozora.invalid`
- Data: `%LOCALAPPDATA%\Yozora\data.json`, camelCase (JavaScriptSerializer compat). Live profile settings: `{lang:"en", engine:"google", wallpaper:"rain", accent:"#9db4ff", motion/httpsOnly/history/restore/rememberClosed:true, autoMini:false}`; folder also has Wallpapers/, Web/. **rs/core Settings defaults differ from live profile** (ddg/starfall/savePasswords false) — fine, serde(default) only fills missing keys.
- Chromium epoch `t/1000 - 11_644_473_600_000`; Firefox `t/1000`
- Filter lists (Protection.cs truth): files **easylist.txt / easyprivacy.txt / easylist-germany.txt**; URLs https://easylist.to/easylist/{easylist,easyprivacy}.txt + https://easylist.to/easylistgermany/easylistgermany.txt; stored `<profile>/Filters/<name>` fallback exe-dir `filters/`; validate first line starts `[Adblock` && size ≥20000; 60 s timeout
- Mutex `Local\YozoraBrowser`; startup registry HKCU `Software\Microsoft\Windows\CurrentVersion\Run` value `"Yozora"` = quoted exepath
- DWM attr 20=1 dark; Win11 attr 35 caption color raw int `0x00200f0d` (verify visually)
- Window default 1200×780×scale, min 640×420×scale, centered, bg #0E1020

## Phase 2 plan (in priority order)
1. ~~Scaffold~~ **DONE & runtime-verified** — remaining: confirm panes render visually (not blank), fill state-push stubs with full default keys so bar.js renders, then **commit the scaffold + ui/ + fixes**.
2. **Port MainForm behavior**: Tab{id,url,title,is_private,pinned,home,loading,view(Option<controller+core>),upgraded,navigating,page_host,icon,blocked}, Add/NewTab/Open/Select/Show/CloseTab/Cycle, Guard (httpsOnly loop-breaker + blockedUrl panel), Persist + 1500 ms debounce save timer (WM_TIMER or PeekMessage timeout), RestoreSession. Site-tab creation with sites/private profiles + all site events incl. NewWindowRequested deferral dance.
3. **Real session restore**: additive camelCase keys only — e.g. Data `active:<tabId>` and/or a `window:{x,y,w,h,maximized}` object, plus per-Saved nothing new (pinned already there); `#[serde(default)]` everywhere; test against populated profile backup (`data.backup-2026-12-27.json` at repo root).
4. **Filter lists + shield**: wire Blocker file loading into yozora-adblock (lists above), WebResourceRequested 403s, DOMContentLoaded CSS+YouTube injection, FaviconChanged icons, ToggleShield→allowAds, UpdateFilters download+validate thread, count badge via state push. Add `Win32_System_Registry` feature when doing startup toggle.
5. **Importer UI**: yozora-importer Find() → sources list; RunImport on std::thread (push importing/importResult in app data); Merge() shortcut filling cap 8.
6. **Commands layer**: full Command dispatch + TrackPopupMenu menus + WM_KEYDOWN shortcuts w/ focus tracking + zoom (controller SetZoomFactor — verify name) + star confirm dialog + PickWallpaper IFileDialog + ClearData flow + registry startup toggle + mini player DevTools PiP.

## Rules of engagement
- **Audit actual files before acting** — handoff is a claim, not proof; read the C# *and* its JS counterpart.
- Port, don't rewrite. Preserve features/compat even when simplifying structure.
- Reuse live `%LOCALAPPDATA%\Yozora` profile + data.json schema (explicit camelCase serde renames).
- Commit after each meaningful milestone.

## Environment gotchas (Git-Bash on Windows)
- Path mangling: builds/runs via `MSYS_NO_PATHCONV=1 cmd /c '...'`.
- **Output-capture rule (learned the hard way, ~90 failed attempts):** a backgrounded run whose stdout is redirected (`… yozora.exe 2>&1' > /tmp/bt.txt &`) must be killed in one bash call and the file read in a **SEPARATE** call — same-call `grep`/`wc` returns "(no output)" or 0 bytes. Recipe:
  ```bash
  # call 1: run + kill
  cd /c/Users/moham/Downloads/Yozora/rs/target/debug && \
    MSYS_NO_PATHCONV=1 cmd /c 'set RUST_BACKTRACE=full&& set YOZORA_DEBUG=1&& yozora.exe 2>&1' > /tmp/bt.txt &
  sleep 8; taskkill //F //IM yozora.exe >/dev/null 2>&1
  # call 2 (MUST be separate):
  wc -c /tmp/bt.txt && cat /tmp/bt.txt | head -20 && cat "$TEMP/yozora-debug.log"
  ```
- `cmd /c 'start "" …'` hangs → use `(./yozora.exe &)`; PowerShell probes must be `.ps1` files in `%TEMP%` run with `-File`; `FindWindowW` fails on the main window → EnumWindows+GetClassNameW.
- Rebuild needs the app killed first (os error 5): `taskkill //F //IM yozora.exe` before cargo build.
- C# csc.exe is **C# 5** only; raw strings with `"#` need r##"..."##.
- sqlite P/Invoke flags `6`; INSERT steps return 101 (Import.cs pattern).
- regex crate: iterate `.chars()` not bytes.
- webview2-com event args are `Option<ICoreWebView2...EventArgs>`; message JSON arrives as PWSTR — CoTaskMemPWSTR frees it.
- windows-rs raw fns (RegGetValueW etc.) live under `windows::Win32::System::Registry` — feature not yet enabled in rs/app.

## Known deferred items
- source/tests/pages.py headless render checks (no Python) — low priority.
- source/build.sh Mono cross-compile untested; native path is build.cmd.
- Dark ContextMenuStrip styling only matters for WinForms-style menus; TrackPopupMenu default styling acceptable unless owner-drawn.

## Useful commands
```bash
cd rs && cargo test --workspace          # expect 8 + 4 + 1 green (+ app tests when they exist)
MSYS_NO_PATHCONV=1 cmd /c 'C:\Users\moham\Downloads\Yozora\source\tests\run.cmd'   # C# suite 55/55
cargo build -p yozora-app && ./target/debug/yozora.exe                             # once scaffold exists
git log --oneline                        # 7d7cd28 → 43eee70 → e610a53 → 2834c6f → d24bb5f (HEAD)
```

## First actions for the next AI
1. `git status` (expect M Cargo.toml, M main.rs, ?? rs/app/ui/) + `cargo test --workspace` green; read this file's session-3 snapshot.
2. Run the app with YOZORA_DEBUG=1 using the two-call capture recipe; check `%TEMP%\yozora-debug.log` shows MAPPING/NAVIGATE/MSG-ready, and screenshot the window (PrintWindow via a .ps1) to settle whether bar/app panes actually render or are blank. Fix whatever is blank (pane sizing in WM_SIZE / state-push stub completeness — fill ALL `{t:"state"}` keys with defaults per the protocol section).
3. **Commit** scaffold + ui/ + set_wstr fix.
4. Then Phase 2 steps 2–6 above, one commit per feature: MainForm behavior/tabs/Guard/Persist → session restore (additive camelCase keys) → filters+shield → importer UI → commands layer.