// Reading list, notes, tab groups, mini player, command palette.
using System;
using System.Linq;
using System.Windows.Forms;

namespace Yozora
{
    public partial class MainForm
    {
        partial void FeatureCommand(string c, string a, string b)
        {
            var d = store.Data;
            var t = active;
            switch (c)
            {
                case "readLater": ReadLater(); break;
                case "delReading": d.reading.RemoveAll(x => x.url == a); Save(); break;
                case "toggleRead":
                    var link = d.reading.FirstOrDefault(x => x.url == a);
                    if (link != null) { link.read = !link.read; Save(); }
                    break;
                case "notes": d.notes = a.Length > 100000 ? a.Substring(0, 100000) : a; Changed(); break;
                case "saveGroup":
                    var pages = tabs.Where(x => !x.isPrivate && !x.home && x.url.Length > 0)
                        .Select(x => new Link { url = x.url, title = x.title }).ToList();
                    if (a.Trim().Length == 0 || pages.Count == 0) { Toast(L("Open some websites and enter a name first.", "Öffne zuerst Websites und gib einen Namen ein.")); break; }
                    d.groups.RemoveAll(g => g.name == a.Trim());
                    d.groups.Add(new Group { name = a.Trim(), pages = pages });
                    Save(); break;
                case "openGroup":
                    var group = d.groups.FirstOrDefault(g => g.name == a);
                    if (group == null) break;
                    if (tabs.Count + group.pages.Count > MaxTabs) { Toast(L("Not enough free tabs.", "Nicht genug freie Tabs.")); break; }
                    Tab first = null;
                    foreach (var p in group.pages.Where(p => Nav.Allowed(p.url)))
                    {
                        var x = Add(false);
                        x.url = p.url; x.title = p.title ?? ""; x.home = false;   // loads when selected
                        if (first == null) first = x;
                    }
                    if (first != null) Select(first);
                    break;
                case "delGroup": d.groups.RemoveAll(g => g.name == a); Save(); break;
                case "mini": Mini(active, false); break;
                case "action":
                    panel = ""; Show(t);
                    if (a == "newtab") NewTab(false);
                    else if (a == "private") NewTab(true);
                    else if (a == "reopen") Reopen();
                    else if (a == "mini") Mini(active, false);
                    else if (a == "readLater") ReadLater();
                    else ShowPanel(a);
                    break;
            }
        }

        void ReadLater()
        {
            var t = active;
            if (t.home || t.url.Length == 0 || t.isPrivate) { Toast(L("Open a normal website first.", "Öffne zuerst eine normale Website.")); return; }
            bool added = Store.Toggle(store.Data.reading, t.url, t.title);
            Save();
            Toast(added ? L("Saved for later.", "Zum Später-Lesen gespeichert.") : L("Removed from reading list.", "Von der Leseliste entfernt."));
        }

        // Uses Chromium's own picture-in-picture window (always on top, resizable).
        async void Mini(Tab t, bool quiet)
        {
            if (t == null || t.view == null || t.view.CoreWebView2 == null) return;
            const string js = "(()=>{const v=[...document.querySelectorAll('video')].find(v=>!v.paused&&!v.ended&&v.videoWidth>0);" +
                "if(!v||!document.pictureInPictureEnabled)return 'none';v.disablePictureInPicture=false;v.requestPictureInPicture().catch(()=>{});return 'ok'})()";
            try
            {
                string args = "{\"expression\":" + new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(js) +
                    ",\"userGesture\":true,\"returnByValue\":true}";
                string result = await t.view.CoreWebView2.CallDevToolsProtocolMethodAsync("Runtime.evaluate", args);
                if (!quiet && !result.Contains("\"ok\""))
                    Toast(L("No playing video found on this page.", "Auf dieser Seite läuft kein Video."));
            }
            catch (Exception e) { if (!quiet) Toast(e.Message); }
        }

        async void AutoMini(Tab t, bool leaving)
        {
            if (!store.Data.settings.autoMini || t == null || t.view == null || t.view.IsDisposed || t.view.CoreWebView2 == null) return;
            if (leaving) { Mini(t, true); return; }
            try { await t.view.CoreWebView2.ExecuteScriptAsync("document.pictureInPictureElement&&document.exitPictureInPicture()"); }
            catch (Exception) { /* page is navigating or closing */ }
        }

        partial void FeatureMenu(ContextMenuStrip m)
        {
            Item(m, L("Reading list", "Leseliste"), delegate { ShowPanel("reading"); });
            Item(m, L("Save page for later\tCtrl+Shift+B", "Seite später lesen\tStrg+Umschalt+B"), ReadLater);
            Item(m, L("Tab groups", "Tab-Gruppen"), delegate { ShowPanel("groups"); });
            Item(m, L("Notes", "Notizen"), delegate { ShowPanel("notes"); });
            Item(m, L("Mini player", "Mini-Player"), delegate { Mini(active, false); });
            Item(m, L("Commands and tabs\tCtrl+Shift+P", "Befehle und Tabs\tStrg+Umschalt+P"), delegate { ShowPanel("commands"); });
        }

        Action FeatureKey(Keys k, bool shift)
        {
            if (shift && (k == Keys.P || k == Keys.A)) return delegate { ShowPanel("commands"); };
            if (shift && k == Keys.B) return ReadLater;
            if (!shift && k == Keys.M) return delegate
            {
                if (active.view != null && active.view.CoreWebView2 != null)
                    active.view.CoreWebView2.IsMuted = !active.view.CoreWebView2.IsMuted;
            };
            return null;
        }
    }
}
