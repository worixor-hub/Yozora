# NEXT.md — where the night shift left off

Last finished: **Task 12 (Extension support)** — committed on `night` (2f1146c).
`rs/app/src/extensions.rs` + hidden sites profile + `ext` command + Extensions
panel. Build clean (zero warnings), all tests pass, not tested in app.

## Open tasks (see TODO.md)

1. **Task 13 — Feature parity audit.** Walk every C# feature in `source/src`
   and confirm the Rust port implements it; list what's missing.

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
- Regenerate the logo with `node rs/app/assets/make_logo.js` (no Python here;
  `make_logo.py` kept as the reference implementation).
- `rs/app/ui/logo.ico` is the runtime icon source; `set_window_icon()` in
  `rs/app/src/main.rs` loads it (ui folder, then exe dir).
- Rules carried over: work only in the project folder, no deletes / git reset /
  clean / push, no browsing or installs (crates.io OK), no delegates, don't
  rewrite `rs/adblock/src/lib.rs`, don't read other browsers' passwords.