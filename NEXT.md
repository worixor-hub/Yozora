# NEXT.md — where the night shift left off

Last finished: **Task 10 (Logo)** — committed on `night`. SVG + multi-size .ico,
window icon wired via WM_SETICON. Build clean, 17 tests pass, not tested in app.

## Open tasks (see TODO.md)

1. **Task 12 — Extension support.** WebView2 extensions so Bitwarden can be
   installed. Plan: check how the C# original / webview2-com exposes extension
   hosting (CoreWebView2 environment options don't cover extensions yet — the
   Win32 `CreateWebView`/`AddWebResourceDefinition`... actually extensions need
   `ICoreWebView2Environment` + the extension API surface; research what
   webview2-com 0.37 exposes before designing).
2. **Task 13 — Feature parity audit.** Walk every C# feature in `source/src`
   and confirm the Rust port implements it; list what's missing.

## Housekeeping notes

- Regenerate the logo with `node rs/app/assets/make_logo.js` (no Python here;
  `make_logo.py` kept as the reference implementation).
- `rs/app/ui/logo.ico` is the runtime icon source; `set_window_icon()` in
  `rs/app/src/main.rs` loads it (ui folder, then exe dir).
- Rules carried over: work only in the project folder, no deletes / git reset /
  clean / push, no browsing or installs (crates.io OK), no delegates, don't
  rewrite `rs/adblock/src/lib.rs`, don't read other browsers' passwords.