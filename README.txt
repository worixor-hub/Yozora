Yozora 2.0 - a small personal browser for Windows 10/11 (x64)
This 2.0 build was compiled on Linux and has been tested on Windows by me.
Checked here: unit tests for addresses, storage, ad blocker and importer (with Linux SQLite), and page rendering in ordinary Chromium.

START
1. Close the old Yozora. Right-click the zip > Properties > tick "Unblock" > OK.
2. Extract it into a new folder and run Yozora\Yozora.exe. Windows may warn because the program is unsigned.
Your data in %LOCALAPPDATA%\Yozora is reused. To be safe, copy data.json from there first.
Needs the Microsoft Edge WebView2 Runtime (normally part of Windows 11) and .NET Framework 4.8.

NEW IN 2.0
- Import: "Import" on the home page. Copies bookmarks and history from Brave, Chrome, Edge, Vivaldi or Firefox
  and fills empty home shortcuts. It never reads saved passwords or cookies, so you sign in to sites again.
  Close the other browser first.
- Ad and tracker blocker (EasyList, EasyPrivacy, EasyList Germany). The shield in the toolbar shows how many
  requests were blocked; click it to allow ads on one site. It is simpler than Brave's: some ads will get through,
  and a site may break (then turn the shield off there). YouTube ad skipping is best effort.
- Lists update only when you press "Update filter lists" in the settings (downloads from easylist.to).
- "Offer to save passwords" (off by default) lets Yozora save logins as you type them.
- New toolbar with site icons, new home page, wallpaper previews, grouped settings.

KEYS
Ctrl+T new tab, Ctrl+W close, Ctrl+Shift+T reopen, Ctrl+Shift+N private, Ctrl+L address bar
Ctrl+D bookmark, Ctrl+H history, Ctrl+Shift+O bookmarks, Ctrl+Shift+B read later
Ctrl+Shift+P commands, Ctrl+M mute, Ctrl+Tab next tab, Ctrl +/-/0 zoom

SHORTCUTS ON THE HOME PAGE: + adds one, right-click removes it.
SEARCH PREFIXES: !g  !ddg  !yt  !w
DATA: %LOCALAPPDATA%\Yozora (delete the folder to remove everything).
"Start with Windows" adds one entry under HKCU\...\Run; turn it off before deleting the program.
FILTER LISTS: by the EasyList authors (https://easylist.to), licence information is in each file's header.
SOURCE: folder "source". build.cmd rebuilds it on Windows (that script is also untested).
