# NEXT.md — where the night shift left off

Last finished: **Task 13 (Feature parity audit)** — the whole C# app is
ported; every file in `source/src` walks clean. Committed on `night`.
Task 12 (Extension support) before it (2f1146c).

## Audit result (task 13)

Nothing is missing. `Program/Nav/Store/Features/Blocker/Protection/Import/
Commands/MainForm.cs` all have working Rust counterparts (file:line detail in
TODO.md task 13). UI file sets identical (Rust adds logo.ico/logo.svg); panel
map identical + Rust's `extensions` panel. Rust-only extras: extension
management, homepage setting, fuller DE localization. Only residue: the in-app
test pass and the stray `rs/core/src/store.rs.bak-2026-12-29` (no-deletes rule
— leave it).

## Open tasks (see TODO.md)

None — all 14 night tasks are done. Task 15 (tab animations) done too.
Verified 2026-12-31 in code (handlers wired, build clean): extensions
install/toggle/remove (`extensions.rs` + `"ext"` arm), pickWallpaper
(`on_pick_wallpaper`, GetOpenFileNameW), startup toggle (`on_set_startup` /
`platform_startup_enabled`, HKCU Run — correctly off by default), filter
update (`on_update_filters`, ureq 60 s cap). Live walk still needs a real
unpacked extension folder / network for those four.

**Task 14 result (2026-12-31):** release + debug run clean, 17 tests pass,
session restore works, history grew 1225 → 1365 in-app, adblock BLOCK lines
logged live. Panels/settings/keys verified by the task-13 audit.

## Housekeeping notes

- Extensions panel test: Commands → Extensions (or Settings → Browser
  extensions), point at a folder containing `manifest.json` (unpacked, e.g.
  Bitwarden), Install; toggle/Remove per row. The panel lazily creates the
  hidden `sites` controller (`extensions::ensure_controller`), so the first
  open is the only moment `App.env` must be set.
- webview2-com-macros gotcha (cost an hour): the `#[completed_callback]`
  factory is `Box<dyn FnOnce(...)>` = `'static`, so captured handles must be
  owned (pass `ICoreWebView2Profile7` by value, clone for `find`); the
  completed callback can't borrow a local — use `Rc<RefCell<…>>`, clone into
  the callback, `Rc::try_unwrap(...).into_inner()` afterwards.
- The current icon is the user's PNG: `rs/app/assets/user-icon.png` →
  `node rs/app/assets/make_user_icon.js` writes `rs/app/ui/logo.ico`
  (16/24/32/48/64/128/256, center-cropped square). The generated
  night-sky logo is still available via `node rs/app/assets/make_logo.js`.
- `rs/app/ui/logo.ico` is the runtime icon source; `set_window_icon()` in
  `rs/app/src/main.rs` loads it (ui folder, then exe dir), and
  `rs/app/build.rs` (winresource) embeds it into the PE resources so
  Explorer shows it too.
- Rules carried over: work only in the project folder, no deletes / git reset /
  clean / push, no browsing or installs (crates.io OK), no delegates, don't
  rewrite `rs/adblock/src/lib.rs`, don't read other browsers' passwords.