# NIGHT.md

I'm asleep. Work on your own and don't wait for answers.
Project: C:\Users\moham\Downloads\Yozora (Rust port in rs\, C# original in source\).

FIRST: save this whole message as NIGHT.md in the project. Re-read NIGHT.md before every
new task, after any context compression, and whenever you're unsure or think you forgot
something. Keep progress in TODO.md (keep tasks already marked done).

SAFETY
- Work only inside the project folder. Don't touch the backup, other folders, the
  registry, system settings or %LOCALAPPDATA%\Yozora.
- Don't delete files or folders, don't use git reset or git clean, don't push.
- Don't browse the web, download files or install programs or agent packages.
  Cargo crates from crates.io are OK if really needed; list them in the report.
- Never read other browsers' passwords or cookies.
- If something isn't allowed or needs me, skip it and write it in REPORT.md.
- No delegates or subagents.

WORKFLOW
- Start: create git branch "night" and commit the current state.
- One task at a time. Compare with the C# code. Close yozora.exe before building.
- After each task run cargo build and cargo test. If both pass, commit, mark it
  "built, not tested in app" and add test steps to REPORT.md.
- If a task still fails after 3 attempts, undo only your own edits for it, note why,
  and go to the next one.
- Don't stop to report. Continue until every task is done or skipped.

TASKS
1. Fix redirects and pop-ups to ad pages (works in C#, not in Rust).
2. Find the filter lists after a clean build; warn if none load.
3. Browser import like Import.cs (bookmarks, history).
4. Main menu and tab menu like MainForm.cs.
5. All other "pending" stubs.
6. Remaining REVIEW.md items.
7. Import switches: bookmarks, history, search engine, homepage.
8. 8+ accent colors and a color picker.
9. Original nature and anime-style wallpapers drawn as SVG; no existing characters.
10. Original night-sky logo (SVG and .ico).
11. Subtle animations, respecting "reduce motion".
12. Extension support (load an unpacked extension folder).
13. List C# features still missing in Rust.

END: finish REPORT.md with what was done, skipped and needs my testing.
