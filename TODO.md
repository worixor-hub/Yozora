# TODO.md — Yozora Rust port

Follow NIGHT.md

- [x] **1. Ad blocker navigation blocking** — built+committed on branch `night` (9da6d7d). Built, not tested in app. — site redirects to ad pages in Rust but not C#. Fix pop-ups, redirects and page-navigation blocking (NavigationStarting / NewWindowRequested / WebResourceRequested Document context). Log blocked + allowed URLs in debug builds only.
- [x] **2. Filter list discovery** — built+committed on `night`. Built, not tested in app.
- [x] **3. Browser import wiring** — built+committed on `night`. Built, not tested in app. (in progress) — connect yozora-importer like Import.cs / Protection.cs RunImport (bookmarks, history), incl. Sources() and result messages.
- [x] **4. Menus** — built+committed on `night` (a60d7d8). Built, not tested in app. — main menu + tab context menus like MainForm.cs TabMenu/MainMenu (+ FeatureMenu items).
- [x] **5. Remaining "pending" stubs** — built on `night`. Built, not tested in app. — wallpaper picker (GetOpenFileNameW + copy to Wallpapers/custom-*), filter update (ureq 60 s download + `[Adblock`/20 KB validate → <profile>/Filters + reload), startup registry (HKCU Run "Yozora" read+write, push_app sends real state).
- [x] **6. Remaining REVIEW.md items** — built on `night` (01395f7). Built, not tested in app. — importer LIMIT/TOP_LIMIT + FileShare copy, favicon clear-on-oversized/empty, is_plain_http loopback parity (+tests), WebView2 runtime pre-check message box.
- [x] **7. Import switches** — per-source options: bookmarks, history, search engine, homepage. Built+committed on `night` (19f3f96). Build clean, 17 tests pass; not tested in app.
- [x] **8. Accent colors** — 8+ presets and a custom color picker. Built+committed on `night` (c50838b). Built, not tested in app.
- [x] **9. Wallpapers** — nature + anime wallpapers; only free-license files or user's own. List sources. Built+committed on `night`. Built, not tested in app. Sources: all 6 built-ins are drawn in code by rs/app/ui/wall.js (Yozora's own authorship, no third-party assets); custom wallpaper = the user's own file via Settings picker.
- [ ] **10. Logo** — original night-sky logo as SVG and .ico.
- [x] **11. Animations** — subtle animations respecting Windows "reduce motion" setting. Built+committed on `night`. Built, not tested in app. `reducedMotion()` in common.js (both UI copies); wall.js `run()` paints one static frame instead of looping when reduced; app.css: panel open fade/slide (`#panel`), home fade-in (`#homeView`), button press (`:active` scale), accent-swatch + wallpaper-tile hover lift; `@media (prefers-reduced-motion: reduce)` kills all animation/transition and the hover/press transforms. Test: Settings → panels/tiles animate softly; Windows Settings → Accessibility → Visual effects → Animation effects off → restart Yozora → wallpaper static, panels open instantly, hover/press show no movement.
- [ ] **12. Extension support** — WebView2 extensions so Bitwarden can be installed.
- [ ] **13. Feature parity audit** — check every C# feature works in Rust; list what's missing.
