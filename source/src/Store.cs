// Local data only. Written atomically as JSON under %LOCALAPPDATA%\Yozora.
using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;

namespace Yozora
{
    public class Link { public string title; public string url; public long time; public bool read; }
    public class Group { public string name; public List<Link> pages = new List<Link>(); }
    public class Saved { public string url; public string title; public bool pinned; }

    public class Settings
    {
        public string lang = "en";
        public string engine = "ddg";
        public string wallpaper = "starfall";
        public string customFile = "";
        public string accent = "#9db4ff";
        public bool motion = true;
        public bool httpsOnly = true;
        public bool history = true;
        public bool restore = true;
        public bool rememberClosed = true;
        public bool autoMini = false;
        public bool adblock = true;
        public List<string> allowAds = new List<string>();
        public bool savePasswords = false;
        public string name = "";
    }

    public class Data
    {
        public Settings settings = new Settings();
        public List<Link> bookmarks = new List<Link>();
        public List<Link> history = new List<Link>();
        public List<Link> reading = new List<Link>();
        public List<Link> shortcuts = new List<Link>();
        public List<Group> groups = new List<Group>();
        public List<Saved> session = new List<Saved>();
        public string notes = "";
    }

    public class Store
    {
        public const int MaxHistory = 5000;
        public readonly string Folder;
        public Data Data = new Data();
        readonly string file;

        public Store(string folder)
        {
            Folder = folder;
            Directory.CreateDirectory(folder);
            file = Path.Combine(folder, "data.json");
            Load();
        }

        static JavaScriptSerializer Json()
        {
            var j = new JavaScriptSerializer();
            j.MaxJsonLength = 32 * 1024 * 1024;
            return j;
        }

        void Load()
        {
            if (!File.Exists(file)) return;
            try
            {
                var d = Json().Deserialize<Data>(File.ReadAllText(file, Encoding.UTF8));
                if (d != null) Data = d;
            }
            catch (Exception)
            {
                // Keep the unreadable file for recovery instead of overwriting it.
                File.Copy(file, file + ".broken-" + DateTime.Now.Ticks, true);
            }
            if (Data.settings == null) Data.settings = new Settings();
            if (Data.settings.allowAds == null) Data.settings.allowAds = new List<string>();
            if (Data.bookmarks == null) Data.bookmarks = new List<Link>();
            if (Data.history == null) Data.history = new List<Link>();
            if (Data.reading == null) Data.reading = new List<Link>();
            if (Data.shortcuts == null) Data.shortcuts = new List<Link>();
            if (Data.groups == null) Data.groups = new List<Group>();
            if (Data.session == null) Data.session = new List<Saved>();
            if (Data.notes == null) Data.notes = "";
        }

        public void Save()
        {
            string tmp = file + ".tmp";
            File.WriteAllText(tmp, Json().Serialize(Data), Encoding.UTF8);
            if (File.Exists(file)) File.Replace(tmp, file, null);
            else File.Move(tmp, file);
        }

        public void Visit(string url, string title)
        {
            if (!Data.settings.history || !Nav.Allowed(url)) return;
            Data.history.RemoveAll(h => h.url == url);
            Data.history.Insert(0, new Link { url = url, title = title, time = Now() });
            if (Data.history.Count > MaxHistory) Data.history.RemoveRange(MaxHistory, Data.history.Count - MaxHistory);
        }

        public static bool Toggle(List<Link> list, string url, string title)
        {
            if (list.RemoveAll(l => l.url == url) > 0) return false;
            list.Insert(0, new Link { url = url, title = title, time = Now() });
            return true;
        }

        public static long Now()
        {
            return (long)(DateTime.UtcNow - new DateTime(1970, 1, 1)).TotalMilliseconds;
        }
    }
}
