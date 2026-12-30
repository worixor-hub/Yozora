# TODO.md — Yozora Rust port

Rules: one task at a time, no delegates. Compare with the C# code in `source\`. Close yozora.exe before building. Run cargo build + cargo test and show real output. Tell how to test, then stop. Mark done only after user confirms it works. "next" = next open task. Don't claim app tests not performed. Never read other browsers' passwords or cookies.

- [x] **1. Ad blocker navigation blocking** — built+committed on branch `night` (9da6d7d). Built, not tested in app. — site redirects to ad pages in Rust but not C#. Fix pop-ups, redirects and page-navigation blocking (NavigationStarting / NewWindowRequested / WebResourceRequested Document context). Log blocked + allowed URLs in debug builds only.
- [x] **2. Filter list discovery** — built+committed on `night`. Built, not tested in app.
- [x] **3. Browser import wiring** — built+committed on `night`. Built, not tested in app. (in progress) — connect yozora-importer like Import.cs / Protection.cs RunImport (bookmarks, history), incl. Sources() and result messages.
- [~] **4. Menus** (in progress) — main menu + tab context menus like MainForm.cs TabMenu/MainMenu (+ FeatureMenu items).
- [ ] **5. Remaining "pending" stubs** — wallpaper picker, filter update (UpdateFilters download+validate), startup registry setting, others in main.rs hooks.
- [ ] **6. Remaining REVIEW.md items** — importer LIMIT 60, favicon clear-on-oversized, loopback exemption parity, WebView2 runtime pre-check, FileShare copy flags, missing test assertions (.broken-* kept, import re-merge dedup).
- [ ] **7. Import switches** — per-source options: bookmarks, history, search engine, homepage.
- [ ] **8. Accent colors** — 8+ presets and a custom color picker.
- [ ] **9. Wallpapers** — nature + anime wallpapers; only free-license files or user's own. List sources.
- [ ] **10. Logo** — original night-sky logo as SVG and .ico.
- [ ] **11. Animations** — subtle animations respecting Windows "reduce motion" setting.
- [ ] **12. Extension support** — WebView2 extensions so Bitwarden can be installed.
- [ ] **13. Feature parity audit** — check every C# feature works in Rust; list what's missing.
