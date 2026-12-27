// Wiring of the ad blocker and the importer into the window, plus the dark menu style.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;

namespace Yozora
{
    public partial class MainForm
    {
        static readonly string[] Lists = { "easylist.txt", "easyprivacy.txt", "easylist-germany.txt" };
        static readonly string[] ListUrls =
        {
            "https://easylist.to/easylist/easylist.txt",
            "https://easylist.to/easylist/easyprivacy.txt",
            "https://easylist.to/easylistgermany/easylistgermany.txt"
        };

        // Skips video ads on YouTube. Depends on YouTube's page layout and can stop working.
        const string YouTube = "if(!window.__yz){window.__yz=1;let was=false,muted=false;setInterval(()=>{" +
            "const p=document.querySelector('.html5-video-player'),v=p&&p.querySelector('video');if(!v)return;" +
            "const ad=p.classList.contains('ad-showing');if(ad){if(!was){muted=v.muted;was=true}v.muted=true;" +
            "if(isFinite(v.duration))v.currentTime=v.duration;" +
            "const s=document.querySelector('.ytp-skip-ad-button,.ytp-ad-skip-button,.ytp-ad-skip-button-modern');if(s)s.click()}" +
            "else if(was){v.muted=muted;was=false}},400)}";

        volatile Blocker blocker;
        bool updating, importing;
        string importResult = "";
        Timer countTimer;

        string FilterFile(string name)
        {
            string updated = Path.Combine(store.Folder, "Filters", name);
            return File.Exists(updated) ? updated : Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "filters", name);
        }

        async void LoadFilters()
        {
            try
            {
                var files = Lists.Select(FilterFile).ToArray();
                blocker = await System.Threading.Tasks.Task.Run(() => Blocker.Load(files));
                PushApp();
            }
            catch (Exception e) { Toast(L("Ad blocker lists could not be loaded: ", "Filterlisten konnten nicht geladen werden: ") + e.Message); }
        }

        // Only runs when the button in the settings is pressed.
        async void UpdateFilters()
        {
            if (updating) return;
            updating = true;
            PushApp();
            try
            {
                string dir = Path.Combine(store.Folder, "Filters");
                Directory.CreateDirectory(dir);
                ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
                for (int i = 0; i < Lists.Length; i++)
                {
                    using (var web = new WebClient())
                    {
                        string tmp = Path.Combine(dir, Lists[i] + ".new");
                        var download = web.DownloadFileTaskAsync(ListUrls[i], tmp);
                        if (await System.Threading.Tasks.Task.WhenAny(download, System.Threading.Tasks.Task.Delay(60000)) != download)
                        {
                            web.CancelAsync();
                            throw new TimeoutException("Download timed out.");
                        }
                        await download;
                        using (var reader = new StreamReader(tmp))
                        {
                            string first = reader.ReadLine() ?? "";
                            if (!first.StartsWith("[Adblock") || new FileInfo(tmp).Length < 20000)
                                throw new InvalidDataException("That was not a filter list.");
                        }
                        string final = Path.Combine(dir, Lists[i]);
                        if (File.Exists(final)) File.Delete(final);
                        File.Move(tmp, final);
                    }
                }
                LoadFilters();
                Toast(L("Filter lists updated.", "Filterlisten aktualisiert."));
            }
            catch (Exception e) { Toast(L("Update failed: ", "Aktualisierung fehlgeschlagen: ") + e.Message); }
            updating = false;
            PushApp();
        }

        bool Shielded(Tab t)
        {
            var s = store.Data.settings;
            return s.adblock && !s.allowAds.Contains(t.pageHost);
        }

        static Kind KindFor(CoreWebView2WebResourceContext c)
        {
            switch (c)
            {
                case CoreWebView2WebResourceContext.Script: return Kind.Script;
                case CoreWebView2WebResourceContext.Image: return Kind.Image;
                case CoreWebView2WebResourceContext.Stylesheet: return Kind.Style;
                case CoreWebView2WebResourceContext.XmlHttpRequest:
                case CoreWebView2WebResourceContext.Fetch: return Kind.Xhr;
                case CoreWebView2WebResourceContext.Document: return Kind.Frame;
                case CoreWebView2WebResourceContext.Font: return Kind.Font;
                case CoreWebView2WebResourceContext.Media: return Kind.Media;
                case CoreWebView2WebResourceContext.Websocket: return Kind.Socket;
                case CoreWebView2WebResourceContext.Ping: return Kind.Ping;
                default: return Kind.Other;
            }
        }

        void Shield(Tab t, CoreWebView2 c)
        {
            if (countTimer == null)
            {
                countTimer = new Timer { Interval = 400 };
                countTimer.Tick += delegate { countTimer.Stop(); PushState(); };
            }
            c.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.All);
            c.WebResourceRequested += delegate(object o, CoreWebView2WebResourceRequestedEventArgs e)
            {
                var b = blocker;
                if (b == null || !Shielded(t)) return;
                // The page you asked for is never blocked, only what it pulls in.
                if (e.ResourceContext == CoreWebView2WebResourceContext.Document && e.Request.Uri == t.navigating) return;
                if (!b.ShouldBlock(e.Request.Uri, t.pageHost, KindFor(e.ResourceContext))) return;
                e.Response = c.Environment.CreateWebResourceResponse(null, 403, "Blocked", "");
                t.blocked++;
                countTimer.Start();
            };
            c.DOMContentLoaded += async delegate
            {
                var b = blocker;
                if (b == null || !Shielded(t)) return;
                try
                {
                    string css = b.Css(t.pageHost);
                    if (css.Length > 0)
                    {
                        var json = new JavaScriptSerializer { MaxJsonLength = 32 * 1024 * 1024 };
                        await c.ExecuteScriptAsync("(t=>{const s=new CSSStyleSheet();s.replaceSync(t);" +
                            "document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]})(" + json.Serialize(css) + ")");
                    }
                    if (t.pageHost == "youtube.com" || t.pageHost.EndsWith(".youtube.com")) await c.ExecuteScriptAsync(YouTube);
                }
                catch (Exception) { /* the page went away while we were working */ }
            };
            c.FaviconChanged += async delegate
            {
                try
                {
                    using (var stream = await c.GetFaviconAsync(CoreWebView2FaviconImageFormat.Png))
                    using (var copy = new MemoryStream())
                    {
                        if (stream == null) return;
                        stream.CopyTo(copy);
                        t.icon = copy.Length > 0 && copy.Length < 100000 ? "data:image/png;base64," + Convert.ToBase64String(copy.ToArray()) : "";
                    }
                    PushState();
                }
                catch (Exception) { /* no icon */ }
            };
        }

        void ToggleShield()
        {
            var t = active;
            if (t.home || t.pageHost.Length == 0) return;
            var s = store.Data.settings;
            if (!s.adblock) { s.adblock = true; s.allowAds.Remove(t.pageHost); }
            else if (!s.allowAds.Remove(t.pageHost)) s.allowAds.Add(t.pageHost);
            Save();
            Toast(Shielded(t) ? L("Shield on for this site.", "Schutz für diese Seite an.") : L("Shield off for this site.", "Schutz für diese Seite aus."));
            if (t.view != null && t.view.CoreWebView2 != null) t.view.CoreWebView2.Reload();
        }

        List<Source> Sources()
        {
            try
            {
                return Import.Find(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData));
            }
            catch (Exception) { return new List<Source>(); }
        }

        // The page only sends a name from the list above, never a file path.
        async void RunImport(string name, string what)
        {
            var source = Sources().FirstOrDefault(x => x.name == name);
            if (source == null || importing) return;
            importing = true;
            importResult = "";
            PushApp();
            try
            {
                bool marks = what.Contains("bookmarks"), history = what.Contains("history");
                var r = await System.Threading.Tasks.Task.Run(() => Import.Read(source, marks, history));
                var n = Import.Merge(store.Data, r);
                importResult = source.name + ": " + n[0] + L(" bookmarks and ", " Lesezeichen und ") + n[1] + L(" history entries added.", " Verlaufseinträge hinzugefügt.");
                if (r.errors.Count > 0)
                    importResult += " " + L("Problem: ", "Problem: ") + string.Join(" ", r.errors.ToArray()) + " " +
                        L("Close that browser completely and try again.", "Schließe den Browser vollständig und versuche es erneut.");
            }
            catch (Exception e) { importResult = e.Message; }
            importing = false;
            Save();
        }
    }

    class DarkMenu : ToolStripProfessionalRenderer
    {
        class Colors : ProfessionalColorTable
        {
            static readonly Color Back = Color.FromArgb(24, 27, 50), Hover = Color.FromArgb(52, 58, 104);
            public override Color ToolStripDropDownBackground { get { return Back; } }
            public override Color ImageMarginGradientBegin { get { return Back; } }
            public override Color ImageMarginGradientMiddle { get { return Back; } }
            public override Color ImageMarginGradientEnd { get { return Back; } }
            public override Color MenuItemSelected { get { return Hover; } }
            public override Color MenuItemBorder { get { return Hover; } }
            public override Color MenuBorder { get { return Hover; } }
            public override Color SeparatorDark { get { return Hover; } }
            public override Color SeparatorLight { get { return Back; } }
        }

        public DarkMenu() : base(new Colors()) { }

        protected override void OnRenderItemText(ToolStripItemTextRenderEventArgs e)
        {
            e.TextColor = Color.FromArgb(232, 234, 255);
            base.OnRenderItemText(e);
        }
    }
}
