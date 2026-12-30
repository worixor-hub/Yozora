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

## Task 3 — Browser import like Import.cs (in progress)
