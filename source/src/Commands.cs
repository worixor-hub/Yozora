// State sent to the trusted pages, commands coming back from them, keyboard shortcuts.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace Yozora
{
    public partial class MainForm
    {
        void Post(WebView2 v, object message)
        {
            if (v.CoreWebView2 == null) return;
            var j = new JavaScriptSerializer();
            j.MaxJsonLength = 32 * 1024 * 1024;
            v.CoreWebView2.PostWebMessageAsJson(j.Serialize(message));
        }

        void Toast(string text)
        {
            if (barReady) Post(bar, new Dictionary<string, object> { { "t", "toast" }, { "text", text } });
        }

        List<object> TabList()
        {
            return tabs.Select(t => (object)new
            {
                id = t.id,
                title = t.home ? "" : (t.title.Length > 0 ? t.title : t.url),
                url = t.home ? "" : t.url,
                isPrivate = t.isPrivate,
                pinned = t.pinned,
                loading = t.loading,
                icon = t.home ? "" : t.icon,
                audio = t.view != null && t.view.CoreWebView2 != null && t.view.CoreWebView2.IsDocumentPlayingAudio,
                muted = t.view != null && t.view.CoreWebView2 != null && t.view.CoreWebView2.IsMuted
            }).ToList();
        }

        void PushState()
        {
            if (!barReady || active == null) return;
            var t = active;
            var c = t.view == null ? null : t.view.CoreWebView2;
            bool web = !t.home && panel.Length == 0;
            var suggestions = t.isPrivate ? new List<Link>()
                : store.Data.bookmarks.Concat(store.Data.history.Take(150)).GroupBy(l => l.url).Select(g => g.First()).Take(300).ToList();
            Post(bar, new
            {
                t = "state",
                lang = store.Data.settings.lang,
                accent = store.Data.settings.accent,
                tabs = TabList(),
                active = t.id,
                url = web ? t.url : "",
                isPrivate = t.isPrivate,
                loading = t.loading,
                canBack = panel.Length > 0 || (c != null && (t.home || c.CanGoBack)),
                canForward = web && c != null && c.CanGoForward,
                bookmarked = store.Data.bookmarks.Any(b => b.url == t.url),
                secure = t.url.StartsWith("https:"),
                web = web,
                suggestions = suggestions,
                adblock = store.Data.settings.adblock,
                shielded = store.Data.settings.adblock && !store.Data.settings.allowAds.Contains(t.pageHost),
                blocked = t.blocked
            });
        }

        void PushApp()
        {
            if (!appReady || active == null) return;
            var d = store.Data;
            Post(app, new
            {
                t = "data",
                view = panel.Length > 0 ? panel : "home",
                isPrivate = active.isPrivate,
                settings = d.settings,
                bookmarks = panel == "bookmarks" ? d.bookmarks : new List<Link>(),
                history = panel == "history" ? d.history : new List<Link>(),
                sources = panel == "import" ? Sources().Select(x => x.name).ToList() : new List<string>(),
                importing = importing,
                importResult = importResult,
                rules = blocker == null ? 0 : blocker.Rules,
                updating = updating,
                reading = d.reading,
                shortcuts = d.shortcuts,
                groups = d.groups,
                notes = d.notes,
                tabs = TabList(),
                blocked = blockedUrl,
                startup = StartupEnabled()
            });
        }

        void Save() { Persist(); PushApp(); PushState(); }

        void Command(string c, string a, string b, WebView2 from)
        {
            if (active == null && c != "ready") return;
            var d = store.Data;
            var s = d.settings;
            var t = active;
            int id;
            Tab target = int.TryParse(a, out id) ? tabs.FirstOrDefault(x => x.id == id) : null;
            var core = t == null || t.view == null ? null : t.view.CoreWebView2;
            switch (c)
            {
                case "ready":
                    if (from == bar) { barReady = true; PushState(); } else { appReady = true; PushApp(); }
                    break;
                case "go": Open(Nav.Resolve(a, s.engine), b == "new", t != null && t.isPrivate); break;
                case "open": Open(a, b == "new", t != null && t.isPrivate); break;
                case "newtab": NewTab(false); break;
                case "private": NewTab(true); break;
                case "select": Select(target); break;
                case "close": if (target != null) CloseTab(target); break;
                case "move": MoveTab(a, b); break;
                case "tabmenu": if (target != null) TabMenu(target); break;
                case "menu": MainMenu(); break;
                case "back":
                    if (panel.Length > 0) { panel = ""; Show(t); }
                    else if (t.home && core != null) { t.home = false; Show(t); }
                    else if (core != null && core.CanGoBack) core.GoBack();
                    break;
                case "forward": if (core != null && core.CanGoForward) core.GoForward(); break;
                case "reload": if (core != null && !t.home) { if (t.loading) { core.Stop(); t.loading = false; PushState(); } else core.Reload(); } break;
                case "home": t.home = true; panel = ""; Show(t); break;
                case "panel": ShowPanel(panel == a ? "" : a); break;
                case "leave": panel = ""; Show(t); break;
                case "star":
                    if (t.home || t.url.Length == 0) break;
                    if (t.isPrivate && !d.bookmarks.Any(x => x.url == t.url) && MessageBox.Show(this,
                        L("Save this private address in your normal bookmarks?", "Diese private Adresse in den normalen Lesezeichen speichern?"),
                        "Yozora", MessageBoxButtons.YesNo) != DialogResult.Yes) break;
                    Store.Toggle(d.bookmarks, t.url, t.title); Save(); break;
                case "delBookmark": d.bookmarks.RemoveAll(x => x.url == a); Save(); break;
                case "delHistory": d.history.RemoveAll(x => x.url == a); Save(); break;
                case "clearHistory": d.history.Clear(); Save(); break;
                case "addShortcut":
                    string u = Nav.Resolve(b, s.engine);
                    if (u != null && a.Trim().Length > 0 && d.shortcuts.Count < 8) { d.shortcuts.Add(new Link { title = a.Trim(), url = u }); Save(); }
                    break;
                case "delShortcut": d.shortcuts.RemoveAll(x => x.url == a); Save(); break;
                case "set": Set(a, b); break;
                case "clearData": ClearData(); break;
                case "pickWallpaper": PickWallpaper(); break;
                case "import": RunImport(a, b); break;
                case "shield": ToggleShield(); break;
                case "updateFilters": UpdateFilters(); break;
                case "startup": SetStartup(a == "True" || a == "true"); PushApp(); break;
                default: Feature(c, a, b); break;
            }
        }

        partial void FeatureCommand(string c, string a, string b);
        void Feature(string c, string a, string b) { FeatureCommand(c, a, b); }

        void Set(string key, string value)
        {
            var s = store.Data.settings;
            bool on = value.ToLowerInvariant() == "true";
            switch (key)
            {
                case "lang": s.lang = value == "de" ? "de" : "en"; break;
                case "engine": if (Nav.Engines.ContainsKey(value)) s.engine = value; break;
                case "wallpaper": s.wallpaper = value; break;
                case "accent": if (System.Text.RegularExpressions.Regex.IsMatch(value, "^#[0-9a-fA-F]{6}$")) s.accent = value; break;
                case "motion": s.motion = on; break;
                case "httpsOnly": s.httpsOnly = on; break;
                case "history": s.history = on; break;
                case "restore": s.restore = on; break;
                case "rememberClosed": s.rememberClosed = on; if (!on) closed.Clear(); break;
                case "autoMini": s.autoMini = on; break;
                case "adblock": s.adblock = on; break;
                case "name": s.name = value.Trim().Length > 30 ? value.Trim().Substring(0, 30) : value.Trim(); break;
                case "savePasswords":
                    s.savePasswords = on;
                    foreach (var x in tabs) if (!x.isPrivate && x.view != null && x.view.CoreWebView2 != null) x.view.CoreWebView2.Settings.IsPasswordAutosaveEnabled = on;
                    break;
            }
            Save();
        }

        async void ClearData()
        {
            if (MessageBox.Show(this, L("Close all website tabs and delete cookies, cache and history?",
                "Alle Website-Tabs schließen und Cookies, Cache und Verlauf löschen?"), "Yozora", MessageBoxButtons.YesNo) != DialogResult.Yes) return;
            try
            {
                foreach (var x in tabs.ToList()) if (x.view != null) { page.Controls.Remove(x.view); x.view.Dispose(); }
                tabs.Clear(); closed.Clear(); active = null;
                var temp = Add(false);
                var v = await CreateView(temp);
                await v.CoreWebView2.Profile.ClearBrowsingDataAsync();
                store.Data.history.Clear();
                tabs.Remove(temp); page.Controls.Remove(v); v.Dispose();
                NewTab(false);
                Save();
                Toast(L("Browsing data deleted.", "Browserdaten gelöscht."));
            }
            catch (Exception e)
            {
                if (tabs.Count == 0) NewTab(false);
                Toast(L("Could not delete data: ", "Daten konnten nicht gelöscht werden: ") + e.Message);
            }
        }

        void PickWallpaper()
        {
            using (var dlg = new OpenFileDialog())
            {
                dlg.Filter = "Image or video|*.png;*.jpg;*.jpeg;*.webp;*.gif;*.mp4;*.webm";
                if (dlg.ShowDialog(this) != DialogResult.OK) return;
                try
                {
                    string ext = Path.GetExtension(dlg.FileName).ToLowerInvariant();
                    if (!new[] { ".png", ".jpg", ".jpeg", ".webp", ".gif", ".mp4", ".webm" }.Contains(ext)) return;
                    if (new FileInfo(dlg.FileName).Length > 300L * 1024 * 1024)
                    {
                        Toast(L("Files up to 300 MB only.", "Nur Dateien bis 300 MB.")); return;
                    }
                    // Unique name, so a previously shown video is never locked or cached.
                    string name = "custom-" + Store.Now() + ext;
                    File.Copy(dlg.FileName, Path.Combine(mediaFolder, name));
                    foreach (var old in Directory.GetFiles(mediaFolder, "custom-*"))
                        if (Path.GetFileName(old) != name) { try { File.Delete(old); } catch (IOException) { } }
                    store.Data.settings.customFile = name;
                    store.Data.settings.wallpaper = "custom";
                    Save();
                }
                catch (Exception e) { Toast(e.Message); }
            }
        }

        const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

        static bool StartupEnabled()
        {
            using (var k = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(RunKey))
                return k != null && k.GetValue("Yozora") != null;
        }

        void SetStartup(bool on)
        {
            using (var k = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(RunKey))
            {
                if (on) k.SetValue("Yozora", "\"" + Application.ExecutablePath + "\"");
                else k.DeleteValue("Yozora", false);
            }
        }

        void MoveTab(string from, string to)
        {
            int a, b;
            if (!int.TryParse(from, out a) || !int.TryParse(to, out b)) return;
            var x = tabs.FirstOrDefault(t => t.id == a);
            int i = tabs.FindIndex(t => t.id == b);
            if (x == null || i < 0) return;
            tabs.Remove(x);
            tabs.Insert(i, x);
            Changed();
        }

        static ToolStripItem Item(ContextMenuStrip m, string text, Action action)
        {
            return m.Items.Add(text, null, delegate { action(); });
        }

        void TabMenu(Tab t)
        {
            var m = new ContextMenuStrip();
            var core = t.view == null ? null : t.view.CoreWebView2;
            Item(m, t.pinned ? L("Unpin", "Lösen") : L("Pin", "Anheften"), delegate { t.pinned = !t.pinned; Changed(); });
            if (!t.home && t.url.Length > 0) Item(m, L("Duplicate", "Duplizieren"), delegate { Open(t.url, true, t.isPrivate); });
            if (core != null) Item(m, core.IsMuted ? L("Unmute", "Ton an") : L("Mute", "Stumm"), delegate { core.IsMuted = !core.IsMuted; });
            m.Items.Add(new ToolStripSeparator());
            Item(m, L("Close", "Schließen"), delegate { CloseTab(t); });
            Item(m, L("Close others", "Andere schließen"), delegate { foreach (var x in tabs.ToList()) if (x != t && !x.pinned) CloseTab(x); });
            m.Show(Cursor.Position);
        }

        void MainMenu()
        {
            var m = new ContextMenuStrip();
            Item(m, L("New tab\tCtrl+T", "Neuer Tab\tStrg+T"), delegate { NewTab(false); });
            Item(m, L("New private tab\tCtrl+Shift+N", "Neuer privater Tab\tStrg+Umschalt+N"), delegate { NewTab(true); });
            Item(m, L("Reopen closed tab\tCtrl+Shift+T", "Geschlossenen Tab öffnen\tStrg+Umschalt+T"), Reopen);
            m.Items.Add(new ToolStripSeparator());
            Item(m, L("Bookmarks", "Lesezeichen"), delegate { ShowPanel("bookmarks"); });
            Item(m, L("History", "Verlauf"), delegate { ShowPanel("history"); });
            Item(m, L("Import from another browser", "Aus anderem Browser importieren"), delegate { importResult = ""; ShowPanel("import"); });
            FeatureMenu(m);
            m.Items.Add(new ToolStripSeparator());
            Item(m, L("Settings", "Einstellungen"), delegate { ShowPanel("settings"); });
            m.Show(Cursor.Position);
        }

        partial void FeatureMenu(ContextMenuStrip m);

        void Reopen()
        {
            if (closed.Count == 0) return;
            var s = closed[0];
            closed.RemoveAt(0);
            Open(s.url, true, false);
        }

        void Zoom(double factor)
        {
            if (active.view == null || active.view.CoreWebView2 == null || active.home) return;
            double z = factor == 0 ? 1 : Math.Max(0.25, Math.Min(4, active.view.ZoomFactor * factor));
            active.view.ZoomFactor = z;
            Toast((int)Math.Round(z * 100) + " %");
        }

        void OnKey(object sender, KeyEventArgs e)
        {
            if (active == null) return;
            bool ctrl = e.Control, shift = e.Shift;
            Action run = null;
            var k = e.KeyCode;
            if (ctrl && !e.Alt)
            {
                if (k == Keys.T) run = shift ? (Action)Reopen : delegate { NewTab(false); };
                else if (k == Keys.N && shift) run = delegate { NewTab(true); };
                else if (k == Keys.W) run = delegate { CloseTab(active); };
                else if (k == Keys.L || k == Keys.K) run = delegate { bar.Focus(); Post(bar, new { t = "focus" }); };
                else if (k == Keys.D) run = delegate { Command("star", "", "", bar); };
                else if (k == Keys.H) run = delegate { ShowPanel("history"); };
                else if (k == Keys.O && shift) run = delegate { ShowPanel("bookmarks"); };
                else if (k == Keys.R) run = delegate { Command("reload", "", "", bar); };
                else if (k == Keys.Tab) run = delegate { Cycle(shift ? -1 : 1); };
                else if (k == Keys.Oemplus || k == Keys.Add) run = delegate { Zoom(1.1); };
                else if (k == Keys.OemMinus || k == Keys.Subtract) run = delegate { Zoom(1 / 1.1); };
                else if (k == Keys.D0 || k == Keys.NumPad0) run = delegate { Zoom(0); };
                else if (k >= Keys.D1 && k <= Keys.D9)
                {
                    int i = k == Keys.D9 ? tabs.Count - 1 : k - Keys.D1;
                    if (i < tabs.Count) run = delegate { Select(tabs[i]); };
                }
                if (run == null) run = FeatureKey(k, shift);
            }
            else if (e.Alt && k == Keys.Left) run = delegate { Command("back", "", "", bar); };
            else if (e.Alt && k == Keys.Right) run = delegate { Command("forward", "", "", bar); };
            else if (e.Alt && k == Keys.Home) run = delegate { Command("home", "", "", bar); };
            else if (k == Keys.F5) run = delegate { Command("reload", "", "", bar); };
            else if (k == Keys.Escape && panel.Length > 0) run = delegate { panel = ""; Show(active); };
            if (run == null) return;
            e.Handled = true;
            e.SuppressKeyPress = true;
            BeginInvoke(run);
        }
    }
}
