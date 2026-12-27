using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace Yozora
{
    class Tab
    {
        public int id;
        public string url = "";      // "" = never navigated
        public string title = "";
        public bool isPrivate, pinned, home, loading;
        public WebView2 view;
        public System.Threading.Tasks.Task<WebView2> ready;
        public string upgraded;      // last http->https upgrade, to stop redirect loops
        public string navigating = "", pageHost = "", icon = "";
        public int blocked;
    }

    public partial class MainForm : Form
    {
        const int MaxTabs = 32;
        const int BarHeight = 90;

        [DllImport("dwmapi.dll")]
        static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

        readonly Store store;
        readonly string webFolder, uiFolder, mediaFolder;
        readonly Panel page = new Panel();
        readonly WebView2 bar = new WebView2(), app = new WebView2();
        readonly List<Tab> tabs = new List<Tab>();
        readonly List<Saved> closed = new List<Saved>();
        readonly Timer saveTimer = new Timer();
        Tab active;
        int nextId = 1;
        string panel = "";           // open internal panel, "" = none
        string blockedUrl = "";
        bool barReady, appReady, fullScreen;
        FormBorderStyle oldBorder;
        FormWindowState oldState;

        public MainForm(Store s)
        {
            store = s;
            webFolder = Path.Combine(s.Folder, "Web");
            mediaFolder = Path.Combine(s.Folder, "Wallpapers");
            uiFolder = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "ui");
            Directory.CreateDirectory(mediaFolder);

            Text = "Yozora";
            BackColor = Color.FromArgb(14, 16, 32);
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch (ArgumentException) { }
            ToolStripManager.Renderer = new DarkMenu();
            AutoScaleMode = AutoScaleMode.None;
            StartPosition = FormStartPosition.CenterScreen;
            float scale;
            using (var g = CreateGraphics()) scale = g.DpiX / 96f;
            Size = new Size((int)(1200 * scale), (int)(780 * scale));
            MinimumSize = new Size((int)(640 * scale), (int)(420 * scale));

            page.Dock = DockStyle.Fill;
            bar.Dock = DockStyle.Top;
            bar.Height = (int)(BarHeight * scale);
            Controls.Add(page);
            Controls.Add(bar);

            saveTimer.Interval = 1500;
            saveTimer.Tick += delegate { saveTimer.Stop(); Persist(); };
            Load += async delegate
            {
                int dark = 1;
                DwmSetWindowAttribute(Handle, 20, ref dark, 4);
                int caption = 0x00200f0d;           // Windows 11: title bar in the toolbar colour (0x00BBGGRR)
                DwmSetWindowAttribute(Handle, 35, ref caption, 4);
                LoadFilters();
                try
                {
                    await InitInternal(bar, "bar.html");
                    app.Dock = DockStyle.Fill;
                    page.Controls.Add(app);
                    await InitInternal(app, "app.html");
                    RestoreSession();
                }
                catch (Exception e)
                {
                    MessageBox.Show(this, "Yozora could not start:\n" + e.Message, "Yozora");
                    Close();
                }
            };
            FormClosing += delegate { Persist(); };
            Resize += delegate { if (WindowState == FormWindowState.Minimized) AutoMini(active, true); else AutoMini(active, false); };
        }

        // ---------- internal (trusted) pages ----------

        async System.Threading.Tasks.Task InitInternal(WebView2 v, string file)
        {
            v.CreationProperties = new CoreWebView2CreationProperties { UserDataFolder = webFolder, ProfileName = "interface" };
            v.DefaultBackgroundColor = Color.FromArgb(14, 16, 32);
            v.AllowExternalDrop = false;
            v.KeyDown += OnKey;
            await v.EnsureCoreWebView2Async(null);
            var c = v.CoreWebView2;
            c.SetVirtualHostNameToFolderMapping(Nav.InternalHost, uiFolder, CoreWebView2HostResourceAccessKind.DenyCors);
            c.SetVirtualHostNameToFolderMapping(Nav.MediaHost, mediaFolder, CoreWebView2HostResourceAccessKind.DenyCors);
            c.Settings.AreDevToolsEnabled = false;
            c.Settings.AreDefaultContextMenusEnabled = false;
            c.Settings.IsStatusBarEnabled = false;
            c.Settings.IsZoomControlEnabled = false;
            c.Settings.AreHostObjectsAllowed = false;
            string home = "https://" + Nav.InternalHost + "/";
            c.NavigationStarting += delegate(object o, CoreWebView2NavigationStartingEventArgs e) { if (!e.Uri.StartsWith(home)) e.Cancel = true; };
            c.NewWindowRequested += delegate(object o, CoreWebView2NewWindowRequestedEventArgs e) { e.Handled = true; };
            c.PermissionRequested += Deny;
            c.WebMessageReceived += delegate(object o, CoreWebView2WebMessageReceivedEventArgs e)
            {
                if (!e.Source.StartsWith(home)) return;
                try
                {
                    var m = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(e.WebMessageAsJson);
                    // Run after the event returns: commands may open menus or dialogs.
                    BeginInvoke((Action)delegate { Command(Str(m, "c"), Str(m, "a"), Str(m, "b"), v); });
                }
                catch (Exception ex) { Toast(ex.Message); }
            };
            c.Navigate(home + file);
        }

        static string Str(Dictionary<string, object> m, string key)
        {
            object o;
            return m.TryGetValue(key, out o) && o != null ? Convert.ToString(o) : "";
        }

        static void Deny(object o, CoreWebView2PermissionRequestedEventArgs e)
        {
            e.State = CoreWebView2PermissionState.Deny;
        }

        // ---------- website tabs (untrusted: no message bridge, no host objects) ----------

        async System.Threading.Tasks.Task<WebView2> CreateView(Tab t)
        {
            var v = new WebView2();
            v.CreationProperties = new CoreWebView2CreationProperties
            {
                UserDataFolder = webFolder,
                ProfileName = t.isPrivate ? "private" : "sites",
                IsInPrivateModeEnabled = t.isPrivate
            };
            v.Dock = DockStyle.Fill;
            v.Visible = false;
            v.AllowExternalDrop = true;
            v.KeyDown += OnKey;
            t.view = v;
            page.Controls.Add(v);
            await v.EnsureCoreWebView2Async(null);
            var c = v.CoreWebView2;
            c.Settings.IsWebMessageEnabled = false;
            c.Settings.AreHostObjectsAllowed = false;
            c.Settings.IsPasswordAutosaveEnabled = !t.isPrivate && store.Data.settings.savePasswords;
            c.Settings.IsGeneralAutofillEnabled = false;
            c.Profile.PreferredTrackingPreventionLevel = CoreWebView2TrackingPreventionLevel.Strict;
            c.PermissionRequested += Deny;
            Shield(t, c);
            c.NavigationStarting += delegate(object o, CoreWebView2NavigationStartingEventArgs e) { Guard(t, e); };
            c.LaunchingExternalUriScheme += delegate(object o, CoreWebView2LaunchingExternalUriSchemeEventArgs e)
            {
                e.Cancel = true;
                Toast(L("Links that open other programs are blocked.", "Links, die andere Programme starten, sind blockiert."));
            };
            c.SourceChanged += delegate { if (c.Source.StartsWith("http")) { t.url = c.Source; Changed(); } };
            c.DocumentTitleChanged += delegate { t.title = c.DocumentTitle; Changed(); };
            c.HistoryChanged += delegate { PushState(); };
            c.NavigationCompleted += delegate(object o, CoreWebView2NavigationCompletedEventArgs e)
            {
                t.loading = false;
                if (e.IsSuccess) t.upgraded = null;
                if (e.IsSuccess && !t.isPrivate) store.Visit(c.Source, c.DocumentTitle);
                Changed();
            };
            c.IsDocumentPlayingAudioChanged += delegate { PushState(); };
            c.IsMutedChanged += delegate { PushState(); };
            c.NewWindowRequested += async delegate(object o, CoreWebView2NewWindowRequestedEventArgs e)
            {
                e.Handled = true;
                if (!e.IsUserInitiated || tabs.Count >= MaxTabs) return;
                if (!Nav.Allowed(e.Uri) && e.Uri != "about:blank") return;
                var deferral = e.GetDeferral();
                try
                {
                    var child = Add(t.isPrivate);
                    child.url = e.Uri;
                    child.home = false;
                    child.ready = CreateView(child);
                    var cv = await child.ready;
                    e.NewWindow = cv.CoreWebView2;
                    Select(child);
                }
                catch (Exception ex) { Toast(ex.Message); }
                finally { deferral.Complete(); }
            };
            c.WindowCloseRequested += delegate { BeginInvoke((Action)delegate { CloseTab(t); }); };
            c.ContainsFullScreenElementChanged += delegate { if (t == active) FullScreen(c.ContainsFullScreenElement); };
            c.ProcessFailed += delegate { Toast(L("The page process stopped. Reload the tab.", "Der Seitenprozess wurde beendet. Lade den Tab neu.")); };
            return v;
        }

        void Guard(Tab t, CoreWebView2NavigationStartingEventArgs e)
        {
            if (e.Uri == "about:blank") return;
            if (!Nav.Allowed(e.Uri)) { e.Cancel = true; return; }
            if (store.Data.settings.httpsOnly && Nav.IsPlainHttp(e.Uri))
            {
                e.Cancel = true;
                string secure = Nav.ToHttps(e.Uri);
                if (t.upgraded != secure)
                {
                    t.upgraded = secure;
                    BeginInvoke((Action)delegate { if (!t.view.IsDisposed) t.view.CoreWebView2.Navigate(secure); });
                }
                else
                {
                    blockedUrl = secure;
                    BeginInvoke((Action)delegate { if (t == active) ShowPanel("blocked"); });
                }
                return;
            }
            t.loading = true;
            t.navigating = e.Uri;
            t.pageHost = new Uri(e.Uri).Host;
            if (!e.IsRedirected) { t.blocked = 0; t.icon = ""; }
            PushState();
        }

        // ---------- tab management ----------

        Tab Add(bool isPrivate)
        {
            var t = new Tab { id = nextId++, isPrivate = isPrivate, home = true };
            tabs.Add(t);
            return t;
        }

        void NewTab(bool isPrivate)
        {
            if (tabs.Count >= MaxTabs) { Toast(L("All 32 tabs are open.", "Alle 32 Tabs sind belegt.")); return; }
            Select(Add(isPrivate));
            bar.Focus();
            Post(bar, new Dictionary<string, object> { { "t", "focus" } });
        }

        async void Open(string url, bool inNewTab, bool isPrivate)
        {
            if (url == null || !Nav.Allowed(url)) { Toast(L("That address cannot be opened.", "Diese Adresse kann nicht geöffnet werden.")); return; }
            if (inNewTab || active == null)
            {
                if (tabs.Count >= MaxTabs) { Toast(L("All 32 tabs are open.", "Alle 32 Tabs sind belegt.")); return; }
                active = Add(isPrivate);
            }
            var t = active;
            t.home = false;
            t.url = url;
            t.upgraded = null;
            panel = "";
            try
            {
                if (t.view == null) t.ready = CreateView(t);
                await t.ready;
                if (t.view.IsDisposed) return;
                t.view.CoreWebView2.Navigate(url);
            }
            catch (Exception ex) { Toast(ex.Message); }
            if (t == active && t.view != null && !t.view.IsDisposed) { Show(t); t.view.Focus(); }
        }

        void Select(Tab t)
        {
            if (t == null || !tabs.Contains(t)) return;
            var old = active;
            if (fullScreen) FullScreen(false);
            active = t;
            panel = "";
            if (old != t) AutoMini(old, true);
            if (!t.home && t.view == null && t.url.Length > 0) { Open(t.url, false, t.isPrivate); return; }
            Show(t);
            AutoMini(t, false);
        }

        void Show(Tab t)
        {
            bool web = panel.Length == 0 && !t.home && t.view != null;
            foreach (var x in tabs) if (x.view != null && (x != t || !web)) x.view.Visible = false;
            if (web) { t.view.Visible = true; t.view.BringToFront(); app.Visible = false; }
            else { app.Visible = true; app.BringToFront(); PushApp(); }
            PushState();
            Text = (t.title.Length > 0 && !t.home ? t.title + " - " : "") + "Yozora";
        }

        void CloseTab(Tab t)
        {
            int i = tabs.IndexOf(t);
            if (i < 0) return;
            if (!t.isPrivate && t.url.Length > 0 && store.Data.settings.rememberClosed)
            {
                closed.Insert(0, new Saved { url = t.url, title = t.title });
                if (closed.Count > 12) closed.RemoveAt(12);
            }
            tabs.RemoveAt(i);
            if (t.view != null) { page.Controls.Remove(t.view); t.view.Dispose(); }
            if (tabs.Count == 0) { active = null; NewTab(false); return; }
            if (t == active) { active = null; Select(tabs[Math.Min(i, tabs.Count - 1)]); }
            else Changed();
        }

        void Cycle(int step)
        {
            int i = tabs.IndexOf(active);
            Select(tabs[(i + step + tabs.Count) % tabs.Count]);
        }

        void RestoreSession()
        {
            if (store.Data.settings.restore)
                foreach (var s in store.Data.session)
                {
                    if (tabs.Count >= MaxTabs || !Nav.Allowed(s.url)) continue;
                    var t = Add(false);
                    t.url = s.url; t.title = s.title ?? ""; t.pinned = s.pinned; t.home = false;
                }
            if (tabs.Count == 0) Add(false);
            Select(tabs[0]);
        }

        void Persist()
        {
            store.Data.session.Clear();
            if (store.Data.settings.restore)
                foreach (var t in tabs)
                    if (!t.isPrivate && t.url.Length > 0 && !t.home)
                        store.Data.session.Add(new Saved { url = t.url, title = t.title, pinned = t.pinned });
            try { store.Save(); }
            catch (Exception e) { Toast(e.Message); }
        }

        void Changed()
        {
            saveTimer.Stop();
            saveTimer.Start();
            PushState();
        }

        void ShowPanel(string name)
        {
            panel = name;
            if (active != null) Show(active);
            app.Focus();
        }

        void FullScreen(bool on)
        {
            if (on == fullScreen) return;
            fullScreen = on;
            if (on)
            {
                oldBorder = FormBorderStyle; oldState = WindowState;
                bar.Visible = false;
                FormBorderStyle = FormBorderStyle.None;
                WindowState = FormWindowState.Normal;
                Bounds = Screen.FromControl(this).Bounds;
            }
            else
            {
                FormBorderStyle = oldBorder;
                WindowState = oldState;
                bar.Visible = true;
            }
        }

        string L(string en, string de) { return store.Data.settings.lang == "de" ? de : en; }
    }
}
