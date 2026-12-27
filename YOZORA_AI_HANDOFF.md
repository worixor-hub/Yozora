# Yozora — AI Project Handoff & Continuation Instructions

> **Purpose:** Give a new coding AI the project history, the current reported implementation state, the user's requirements, and a safe order of work. Treat this document as a handoff, **not as proof that every described feature exists**. The first job is to inspect the actual files and verify the claims below.

## 1. Your role and overall objective

Act as the senior Rust/Windows browser engineer responsible for continuing **Yozora**, the user's Windows desktop browser.

The long-term goal is a polished, privacy-focused browser with:

- A reliable Chromium-based rendering engine using **Microsoft WebView2**.
- A **Rust-based browser core** for navigation, tabs, sessions, storage, privacy, ad blocking, importing, downloads, and settings.
- A refined, animated user interface that preserves and improves the existing Yozora design.
- Anime-inspired animated and video wallpapers for the new-tab page.
- Real ad and tracker blocking, not merely a decorative shield or counter.
- Browser-data import from Brave, Chrome, Edge, Vivaldi, and Firefox where technically and safely supported.
- **Reliable session restoration:** after closing and reopening Yozora, the user's normal tabs should return in their previous order, with the previously active tab selected. Pinned state and useful window state should also survive where possible.

Do not create a new browser from scratch if the existing project can be continued. Preserve useful features, visual assets, data, tests, and compatibility. Do not remove working functionality just to simplify the port.

## 2. Project history and reported state

The project began as a Windows browser implemented in C# WinForms with WebView2. The original source was reported to contain:

- `Program.cs`, `MainForm.cs`, `Nav.cs`, `Store.cs`, `Features.cs`, and `Commands.cs`.
- HTML/CSS/JavaScript internal pages for the browser toolbar and new-tab/home page.
- Four procedural anime-inspired canvas wallpaper scenes (starfall hill, cherry-blossom evening, rainy window, and summer sea), plus custom image/video wallpaper support.
- Tabs, private browsing, address/search handling, bookmarks, history, reading list, notes, tab groups, shortcuts, command palette, and a mini-player.
- Tests for navigation/storage and a Playwright-based UI-page harness.

The original architecture was reported as **C# WinForms + WebView2 on .NET Framework 4.8**. The existing UI is HTML/CSS/JavaScript hosted inside trusted WebView2 views. Website tabs are separate WebView2 views and should not receive the trusted internal-page message bridge or host objects.

### 2.1 Reported C# 2.0 work

A previous AI then reported that it had completed a C# 2.0 update and generated a `Yozora.zip`. According to its report, the changes included:

- A refreshed toolbar and home/new-tab page, including site icons, a greeting, wallpaper previews, and tidier settings.
- An import screen for bookmarks and browsing history from Brave, Chrome, Edge, Vivaldi, and Firefox.
- An ad blocker using EasyList, EasyPrivacy, and a German filter list, with a toolbar shield, blocked-request counter, and per-site on/off control.
- A larger history limit (the previous AI corrected a test assumption from 500 to 5,000 entries).
- A reported test result of **55 passing tests**.
- A report that the pages rendered in Chromium without errors.

Important limitations explicitly reported by that AI:

- It **did not run the new build on Windows**.
- It **did not import saved passwords/logins**. Users would need to sign in to sites again after migration.
- It described the ad blocker as simpler than Brave's and warned that some ads may remain, including YouTube video ads.
- It said an EasyList test rule allowing a script on `spiegel.de` was expected behavior, not a blocker failure.
- It asked the user to back up `%LOCALAPPDATA%\Yozora\data.json` before testing the ZIP.

**Do not assume the ZIP exists or that these features are present in the current working tree. Verify the files and code.** If `Yozora.zip` exists, inspect its contents and compare it with the current source. Do not overwrite or delete the user's existing ZIP or profile data.

### 2.2 Reported Rust port work

After the C# 2.0 work, a previous AI began porting the browser to Rust. Its transcript reports:

- The official Rust download server was unavailable from that environment.
- It installed Debian/Ubuntu-packaged **Rust 1.89**, Cargo 1.89, Rust source, and MinGW-w64/binutils packages.
- It created a Rust workspace at `/home/claude/yz/rs` with four members:
  - `core` (`yozora-core`)
  - `adblock` (`yozora-adblock`)
  - `importer` (`yozora-importer`)
  - `app`
- The workspace uses Rust edition 2021 and reports version 2.0.0.
- The libraries include dependencies such as Serde/JSON and URL handling; exact dependencies and implementations must be confirmed from the actual `Cargo.toml` files.
- It began implementing navigation/address resolution, storage, ad-block matching, and browser-profile import parsing.
- It ran Rust library tests on Linux. The output shown in the transcript reported:
  - `yozora-adblock`: 2 tests passed.
  - `yozora-core`: 3 tests passed.
  - `yozora-importer`: 1 test passed.
  - **Total: 6 unit tests passed**, with doc-tests also completing successfully (zero doc-tests in the shown output).

The shown test names included navigation resolution/scheme handling, storage persistence, ad-block rule tests, and a fake-profile importer test.

The transcript also contains requests or plans for:

- A Win32 + WebView2 host using the same UI pages.
- Windows cross-compilation.
- A parity/safety review and ZIP packaging.

However, the transcript excerpt does **not** show convincing proof that the Rust Win32/WebView2 host was completed, that the Windows executable linked successfully, that WebView2 request interception was proven, or that a full Rust browser ran on Windows.

**Treat the Rust libraries as partially implemented and Linux-tested only until you inspect the current files and reproduce the tests. Do not claim a working Rust browser executable unless you actually build and run it on Windows.**

## 3. Important path and environment clues

Different AI sessions referenced different paths:

- User's Windows project path: `C:\Users\moham\Downloads\Yozora`.
- A prior Linux/agent workspace referenced: `/home/claude/yz/app` for the C# source and `/home/claude/yz/rs` for the Rust workspace.
- An earlier audit mentioned a `rust/` folder, while the later port transcript created `rs/`.

These may be separate copies or environments. **Do not assume they are the same directory.** At the start of your work:

1. Identify the actual project root available in your current environment.
2. List the complete directory tree, including hidden files and build scripts.
3. Locate the C# source, UI assets, tests, release output, ZIP files, and every Rust `Cargo.toml`.
4. Determine which copy is authoritative and whether there are multiple competing versions.
5. Do not delete, rename, or overwrite any candidate project copy until you have identified it.

## 4. User requirements that must remain explicit

### 4.1 Rust-first browser core

The user wants the browser's core functionality built with Rust. Prefer a native Rust Windows host using WebView2, reusing the existing HTML/CSS/JS internal UI where practical.

Do not build a rendering engine from scratch. WebView2 already provides Chromium-based page rendering on Windows and is the current project's engine.

Keep the architecture modular. A sensible separation is:

- `yozora-core`: browser state, tabs, navigation, session model, settings, persistence interfaces, and shared types.
- `yozora-adblock`: filter parsing/matching, filter-list management, allowlists, and counters.
- `yozora-importer`: browser detection, read-only profile access, parsing, deduplication, and import reports.
- `app`: Windows window/message loop, WebView2 COM hosting, browser lifecycle, UI bridge, downloads, permissions, and packaging.

Adapt this layout to what is actually present; do not duplicate crates or create a second workspace unnecessarily.

### 4.2 WebView2 and request interception

Keep WebView2 unless a reproducible technical blocker makes it unsuitable. CEF would introduce a much larger packaging and maintenance burden; do not migrate to CEF without a compelling, demonstrated reason.

The ad blocker must intercept real website requests. Investigate and prove the available WebView2 request-interception mechanism (for example, `WebResourceRequested` and its filters) with the actual SDK/runtime used by the project. Build a minimal test that intercepts and cancels a known request before implementing a full filter pipeline.

Do not claim network-level blocking based only on URL text checks, a UI counter, CSS hiding, or a mocked test.

### 4.3 Ad blocking

The intended feature set is:

- EasyList and EasyPrivacy support, plus an appropriate German regional list.
- Network request rules and exception/allow rules.
- Third-party matching and resource-type options to the extent supported by the implemented parser.
- Per-site enable/disable and allowlisting.
- Real counters based on requests actually blocked.
- Safe filter-list updates over HTTPS, with validation, size limits, and last-known-good fallback.
- Clear explanation of any unsupported rule syntax or WebView2 interception gaps.

Do not describe the implementation as equivalent to Brave or uBlock Origin unless comprehensive compatibility and real-world testing justify that claim.

### 4.4 Browser-data import

The previously reported C# 2.0 import screen was said to import **bookmarks and history**, not passwords. The Rust importer may have parser tests, but its actual capabilities must be verified.

Prioritize a secure, read-only migration flow:

- Detect installed browser profiles and let the user choose a profile.
- Import bookmarks and history first, preserving bookmark folders where possible.
- Support Chrome, Brave, Edge, Vivaldi, and Firefox where practical.
- Avoid duplicate entries and preserve useful metadata.
- Never modify or delete source browser data.
- Handle SQLite databases safely, including WAL files and running-browser locks. If necessary, ask the user to close the source browser rather than risk an inconsistent copy.
- Show categories available, progress, skipped items, and errors.

Password/cookie migration is **not currently confirmed**. Do not implement credential decryption casually. If credentials are ever supported, use documented OS-protected mechanisms with user consent, never bypass encryption, never store plaintext, and document unsupported profile/key formats. It is acceptable for the first stable importer to omit passwords and cookies and clearly explain that users may need to sign in again.

### 4.5 Session restore — critical requirement

The user explicitly requires that closing Yozora and opening it again restores their open tabs.

The older C# implementation was reported to already save and restore normal tabs, but the prior audit identified gaps. The new implementation must verify and improve this behavior.

At minimum, persist and restore:

- The list of normal (non-private) open tabs.
- Tab order.
- Each tab's URL and, where useful, title.
- Pinned state.
- The previously active tab.
- Window size and position, and maximized state where safe.

Reliability requirements:

- Save on tab creation/close/reorder/navigation and active-tab changes using a debounce.
- Flush on orderly application shutdown.
- Periodically checkpoint the session (for example, every 20–30 seconds) so a crash loses as little state as practical.
- Write atomically or transactionally so a crash cannot leave a half-written session.
- Validate restored URLs and ignore unsafe/invalid entries.
- Restore lazily so opening a session with many tabs does not load every page simultaneously.
- Avoid restoring private/incognito tabs by default. Never persist private URLs or private history unless the user explicitly opts into a clearly explained behavior; the safe default is to exclude them.
- Provide a setting to disable session restoration and a clear way to start a clean session.
- Recover gracefully from a missing, corrupt, or older session format.

Do not claim crash-proof behavior. Explain the checkpoint interval and test orderly close, forced process termination, corrupt session data, and the restore-disabled setting.

### 4.6 UI, animations, and wallpapers

Preserve the existing Yozora aesthetic and existing wallpaper scenes. Improve rather than replace them blindly.

The desired polish includes:

- Fluid tab open/close/reorder/switch animations.
- Smooth address-bar focus and search interactions.
- Animated panels, menus, toasts, loading indicators, and transitions.
- Restrained glass/blur/reflection effects.
- A gallery with wallpaper previews, categories, and custom image/video import.
- MP4/WebM video wallpaper support if supported by the chosen WebView2 runtime.
- Smooth wallpaper switching, reduced-motion mode, and static wallpaper option.
- Pause or reduce wallpaper playback when the new-tab view is hidden or inactive.
- Keep animations GPU-friendly and avoid sacrificing browser responsiveness.

Respect Windows reduced-motion settings and the app's own motion setting. Do not animate layout-heavy properties unnecessarily.

### 4.7 Downloads and permissions

The previous audit reported no proper download manager and blanket-denied website permissions. These remain expected areas of work unless the current source proves otherwise.

Implement:

- Download start, destination selection, progress, completion, cancellation, and error handling.
- A downloads panel/history.
- Per-site permission decisions (ask/allow/block where appropriate), with clear user controls.
- Secure defaults and no automatic granting of sensitive permissions.

### 4.8 Privacy and security

Maintain these principles:

- No telemetry by default.
- No sending browser/profile data to external servers without clear consent.
- No trusted message bridge or host objects exposed to ordinary websites.
- Strict validation of UI-to-host commands.
- Private browsing separated from normal profile data.
- Safe URL and scheme validation.
- Granular clear-browsing-data controls.
- Dependencies and update sources reviewed for security.

## 5. Required first action: audit the actual current files

Before editing code, provide a concise, evidence-based status report containing:

1. The actual project root and directory layout.
2. Which C# 2.0 changes are present (importer, ad blocker, redesigned UI, etc.).
3. Which Rust crates and modules exist, with a brief description of actual implementations.
4. Whether a Rust Windows app/host exists and whether it compiles.
5. Whether a real WebView2 window opens and website tabs navigate.
6. Whether request interception has been tested successfully.
7. Whether the current app restores tabs, active tab, order, and pinned state after restart.
8. Which tests you ran, the exact commands, and exact pass/fail counts.
9. Which things remain unverified because they require a real Windows environment.

Inspect source files rather than relying on old AI summaries. If a ZIP is the only copy of a feature, extract it into a separate comparison directory; do not overwrite the working tree.

## 6. Implementation order

After the audit, proceed in this order. Do not stop at a roadmap unless a real blocker prevents implementation.

### Phase 0 — Preserve and baseline

- Make a safe backup or branch before modifying anything.
- Identify the canonical source tree.
- Build/test the existing C# 2.0 implementation if available.
- Run all Rust tests that can run in the current environment.
- Record a baseline checklist and build commands.
- Preserve the original C# implementation as a reference until Rust parity is demonstrated.

### Phase 1 — Make the Rust workspace reproducible

- Verify the installed Rust version, target triple, linker, Windows SDK/toolchain, and required WebView2 SDK/runtime dependencies.
- Build a trivial program for the intended target to prove compilation and linking.
- Run `cargo fmt --check`, `cargo check --workspace`, and `cargo test --workspace` as applicable.
- If cross-compiling from Linux, explicitly verify the Windows target and linker configuration. A successful Linux `cargo test` does **not** prove that the Windows app links.
- Prefer the `x86_64-pc-windows-msvc` target for native Windows development when MSVC Build Tools and the Windows SDK are installed. If only a GNU cross-toolchain is available, document that choice and its limitations; do not pretend it is MSVC.

### Phase 2 — Prove the Rust WebView2 host

- Create a real Windows window and host a WebView2 controller from Rust.
- Reuse the existing trusted internal HTML/CSS/JS pages where practical.
- Preserve the security boundary: website tabs must not receive the trusted UI message bridge or host objects.
- Implement the minimum browser shell: create/select/close tabs, navigate, back/forward/reload, and communicate with the internal UI.
- Prove on Windows that the executable launches, WebView2 initializes, internal pages load, and a website navigates.
- Do not mark the host complete based only on compiling library crates.

### Phase 3 — Port core browser behavior and session restoration

- Port navigation/address resolution and its tests.
- Implement tab lifecycle and private-profile separation.
- Implement session persistence and restore as specified in section 4.5.
- Migrate the existing `data.json` data safely if the new storage schema changes. Keep the original data backed up and make migration repeat-safe.
- If SQLite is selected, use transactions and a tested schema migration path. Do not migrate merely for fashion if the existing store is safer to preserve temporarily.
- Verify restart behavior with several tabs, reordered tabs, pinned tabs, and a selected active tab.

### Phase 4 — Real ad-blocking pipeline

- Prove request interception first.
- Integrate the Rust rule engine with WebView2 request interception.
- Test real request cancellation and exception handling.
- Integrate filter lists and safe updates.
- Wire counters and per-site controls to actual interception events.
- Test both ad-heavy and ordinary websites to detect false positives and broken pages.

### Phase 5 — Importer

- Verify profile discovery and parsers against fixtures.
- Implement bookmarks and history imports with deduplication and progress reporting.
- Support browser profiles safely and read-only.
- Keep credentials out of scope unless a secure and supportable method is proven.

### Phase 6 — Downloads, permissions, and privacy controls

- Implement download management and site permission controls.
- Verify clear-data and private-browsing behavior.
- Perform a security review of all UI bridge commands and navigation paths.

### Phase 7 — UI polish and wallpapers

- Port and refine the existing UI, preserving user-facing functionality.
- Add high-quality transitions and animation without impairing performance.
- Expand the wallpaper gallery and custom wallpaper experience.
- Test reduced-motion and inactive-page playback behavior.

### Phase 8 — Final hardening and release

- Run all unit/integration/UI tests.
- Build the Windows release from a clean checkout.
- Test on Windows, not only Linux.
- Verify session restoration and profile migration on a real user profile using backups/test profiles.
- Measure startup time, idle RAM, and memory with multiple tabs; report actual results, not estimates.
- Create a release ZIP with a clear README, build information, known limitations, and upgrade/data-backup instructions.
- Keep the existing C# build available until the Rust build reaches verified feature parity.

## 7. Engineering rules

These rules are mandatory:

1. **Inspect before editing.** Do not assume old summaries match the current tree.
2. **Do real work.** After the audit, implement the next achievable phase instead of only writing another plan.
3. **No fake features.** A visible control must perform its advertised action. Do not present mock counters or placeholder screens as functional.
4. **No false completion claims.** Separate `implemented`, `unit-tested`, `built`, and `manually verified on Windows` statuses.
5. **Show exact test evidence.** Include commands and pass/fail counts. Never invent test results.
6. **Preserve user data.** Back up before schema changes. Never delete browser profiles or source-browser data.
7. **Keep changes incremental.** Prefer small, reviewable steps with tests over a large rewrite.
8. **Respect security boundaries.** The internal UI is trusted; arbitrary websites are not.
9. **Be honest about cross-platform limits.** Linux unit tests do not establish Windows WebView2 functionality.
10. **Do not silently remove features.** If something cannot be ported, explain why and provide a safe alternative.
11. **Do not use a self-browsing engine implementation.** Keep WebView2 as the rendering engine unless a concrete blocker justifies a change.
12. **Do not expose or bypass credentials.** No password/cookie decryption without a supported, consent-based, OS-protected approach.

## 8. Definition of done

Yozora is not considered a finished Rust browser just because `cargo test` passes. At minimum, the final release must satisfy all applicable items below:

- [ ] Rust workspace builds cleanly.
- [ ] Rust Windows application links and launches on Windows.
- [ ] WebView2 runtime initializes and loads websites.
- [ ] Internal UI bridge works without exposing it to ordinary websites.
- [ ] Tabs, navigation, bookmarks, history, settings, and private mode work.
- [ ] Closing and reopening restores normal tabs, order, pinned state, and active tab.
- [ ] Session data is safely checkpointed and corruption is handled gracefully.
- [ ] Ad blocking is proven to cancel real network requests.
- [ ] Per-site blocking controls and counters reflect real events.
- [ ] Browser import works for the categories and browsers claimed in the UI.
- [ ] Downloads and website permissions work if exposed in the release.
- [ ] Existing wallpaper scenes and custom wallpapers work; new gallery features work if exposed.
- [ ] Reduced-motion settings are respected.
- [ ] Regression tests and a clean Windows build pass.
- [ ] README accurately lists supported features, limitations, and backup/upgrade steps.

## 9. What to report back to the user

Start with a short message confirming the actual project root and the files you found. Then provide the audit table with these statuses:

- **Verified working**
- **Present but not yet verified**
- **Partially implemented**
- **Missing**
- **Blocked by environment/toolchain**

After that, continue with the highest-priority implementation step you can genuinely complete. The user's special priority is that **Yozora must remember and restore their open tabs when they close and reopen the browser**.

Do not ask the user to repeat requirements already stated in this handoff. If a toolchain or environment problem blocks progress, explain the exact error, what has been verified, and the single best next action.
