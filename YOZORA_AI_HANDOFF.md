# Yozora — AI Handoff (updated 2026-12-27, post Phase 1)

## What Yozora is
A Windows desktop browser: privacy-focused, WebView2-rendered, anime-wallpaper new-tab UI.
Originally written in **C# / WinForms** targeting .NET Framework 2.0 (Mono-built release lives in `Yozora/`).
We are porting it to a **Rust workspace** (`rs/`) while preserving every existing feature, asset, and the live profile's data format.

## Where we are (verify, don't trust — audit first)
- Root: `C:\Users\moham\Downloads\Yozora`
  - `README.txt`, this file
  - `source/` — C# sources (`src/*.cs`, `ui/*.{html,css,js}`, `filters/`, `tests/`) + Mono-built release copy in `Yozora/`
  - `rs/` — **new Rust workspace** (Phase 1 complete)
  - `.git` — git history; `%LOCALAPPDATA%\Yozora\data.backup-2026-12-27.json` — profile backup
- Git log:
  - `7d7cd28` Baseline snapshot (C# source + release, pre-modification)
  - `43eee70` Phase 0: native Windows test run **55/55**, `Fixture.cs` replaces `fixture.py` (no Python needed)
  - `e610a53` Phase 1: Rust workspace core/adblock/importer/app, all tests green

### Verified state right now
- `cd rs && cargo test --workspace` → **core 8/8, adblock 4/4 (incl. real filter lists), importer 1/1 — ALL GREEN** (committed)
- Native C# reference suite: `MSYS_NO_PATHCONV=1 cmd /c 'C:\Users\moham\Downloads\Yozora\source\tests\run.cmd'` → 55/55
- Rust toolchain: cargo/rustc **1.101.0**, default host `x86_64-pc-windows-msvc`, VS 2022 Build Tools present, WebView2 Runtime 159.0.4402.78 installed
- No Python on the machine (only Store alias) — everything must be Rust/C#

## Rust workspace layout (`rs/`)
```
rs/Cargo.toml        [workspace] members = core, adblock, importer, app
rs/core      yozora-core    Nav parsing (InternalHost "yozora.invalid", MediaHost), Store: data.json load/save
                             with camelCase serde renames matching C# JavaScriptSerializer output, corrupt-file
                             recovery to data.json.broken-<ms>
rs/adblock   yozora-adblock Rule/Page/Skip option parser + matcher; tests against real source/filters lists
                             (148537 rules parse in ~460 ms)
rs/importer  yozora-importer Brave/Chrome/Edge/Vivaldi/Firefox bookmark+history import via rusqlite (bundled);
                             copies DB (+wal/-journal) to temp dir first; BoxResult<T> = Result<T, Box<dyn Error>>
rs/app       yozora-app     STUB ONLY — placeholder main.rs. THIS IS THE NEXT BIG PIECE (Phase 2).
```

## C# reference sources (`source/src/`, line counts)
- `MainForm.cs` 389 — WinForms window, tab bar, WebView2 host, session save/restore
- `Commands.cs` 361 — address bar commands, keyboard shortcuts, new-tab page actions
- `Blocker.cs` 272 — filter-list loading/updating, shield allowlist UI glue (lists from easylist.to, stored under `%LOCALAPPDATA%\Yozora\Filters`)
- `Protection.cs` 243 — privacy settings surface
- `Import.cs` 226 — importer engine + merge() shortcut filling (max 8 shortcuts)
- `Store.cs` 119 — data.json read/write, defaults
- `Features.cs` 113, `Nav.cs` 86, `Program.cs` 37 (mutex `Local\YozoraBrowser`)
- UI assets (`source/ui/`): `app.html/app.css`, `bar.html/bar.css/bar.js`, `common.js`, `wall.js` (4 procedural wallpapers: starfall/sakura/rain/sea), plus `Program.cs` for the app pages

## Key constants & formats (must not drift)
- `MaxTabs = 32`, `BarHeight = 90`, `MaxHistory = 5000`, importer query `LIMIT ?` with LIMIT=5000, top-sites `LIMIT 60`, shortcuts cap **8**
- Internal host `yozora.invalid`; media host `media.yozora.invalid`
- Data file: `%LOCALAPPDATA%\Yozora\data.json`, camelCase keys (C# JavaScriptSerializer compat). Live profile settings: `{lang:"en", engine:"google", wallpaper:"rain", accent:"#9db4ff", motion/httpsOnly/history/restore/rememberClosed:true, autoMini:false}`; 7 history entries; bookmarks/reading/shortcuts/groups/session currently empty; `notes:""`. Folder also has `Wallpapers/` and `Web/`.
- Chromium epoch: `t/1000 - 11_644_473_600_000`; Firefox: `t/1000`

## Phase 2 — the next job (in priority order)
1. **`rs/app`: Win32 window + WebView2 host** porting `MainForm.cs`. Suggested stack: `windows` crate (or `webview2-com`) for the WebView2 control, raw CreateWindow or winit; load `source/ui/` assets from disk or embed via `include_str!`; bridge with `PostWebMessageAsJson` / `add_message_received` (port of C# `app.js` ↔ `MainForm` message protocol — read both sides carefully).
2. **Session restore, for real**: tab order, active tab selected, pinned tabs, window size/position surviving restarts. Currently `"session":[]` in the live profile — port `MainForm.cs` session save/restore logic and test it against a populated profile.
3. **Filter-list loading/updating + shield allowlist** (port `Blocker.cs`; feed parsed lists into `yozora-adblock`).
4. **Importer UI**: home-page "Import" flow, bookmarks+history only (no passwords/cookies), wire `rs/importer` results in; port `merge()` shortcut filling.
5. Commands layer: address bar, keyboard shortcuts, new-tab actions (port `Commands.cs`).

## Rules of engagement
- **Audit actual files before acting** — the handoff is a claim, not proof. Read the C# file you're porting *and* its JS counterpart.
- Port; don't rewrite from scratch. Preserve features/compat even when simplifying code structure.
- Reuse the live `%LOCALAPPDATA%\Yozora` profile and its `data.json` schema (explicit camelCase serde renames).
- Commit to git after each meaningful milestone. Baseline exists — no need for another full backup, but snapshot before risky moves.

## Environment gotchas (Git-Bash on Windows)
- Path mangling bites: run builds with `MSYS_NO_PATHCONV=1 cmd /c '...'` or from plain bash carefully.
- C# framework `csc.exe` is **C# 5** only (no pattern matching); raw strings containing `"#` need `r##"..."##`.
- sqlite P/Invoke: open flags `6` = READWRITE|CREATE; INSERT steps return `101`; use `winsqlite3.dll` like `Import.cs` does.
- `regex` crate needs `.chars()` for char iteration (not byte indices).

## Known deferred items
- `source/tests/pages.py` — headless Chromium render checks of UI pages via Playwright; can't run (no Python). Either install Python+Playwright or write a Rust equivalent later. Low priority.
- `source/build.sh` (Mono cross-compile) untested on this machine; `build.cmd` is the native C# path.

## Useful commands
```bash
cd rs && cargo test --workspace          # expect: 8 + 4 + 1 green
MSYS_NO_PATHCONV=1 cmd /c 'C:\Users\moham\Downloads\Yozora\source\tests\run.cmd'   # C# reference suite, 55/55
git log --oneline                        # history above
```

## First actions for the next AI
1. `git status` + `cargo test --workspace` to confirm green baseline; skim `rs/*/src/lib.rs`.
2. Read `source/src/MainForm.cs` and `source/ui/app.js`+`bar.js` **in full** — they define the message protocol Phase 2 must reproduce.
3. Decide WebView2 binding (`webview2-com` crate vs raw COM) and scaffold `rs/app`: window creation, WebView2 init, load app page, two-way JSON bridge echo test.
4. Then work the Phase 2 list in order; commit per feature.