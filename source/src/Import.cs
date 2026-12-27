// Reads bookmarks and history from other browsers on this PC.
// Deliberately does NOT open their password or cookie stores.
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Web.Script.Serialization;

namespace Yozora
{
    public class Source { public string name; public string folder; public bool firefox; }

    public class Imported
    {
        public List<Link> bookmarks = new List<Link>();
        public List<Link> history = new List<Link>();
        public List<Link> top = new List<Link>();
        public List<string> errors = new List<string>();
    }

    public static class Import
    {
        const int Limit = 5000;

        public static List<Source> Find(string local, string roaming)
        {
            var found = new List<Source>();
            var chromium = new[]
            {
                new[] { "Brave", @"BraveSoftware/Brave-Browser/User Data" },
                new[] { "Chrome", @"Google/Chrome/User Data" },
                new[] { "Edge", @"Microsoft/Edge/User Data" },
                new[] { "Vivaldi", @"Vivaldi/User Data" }
            };
            foreach (var b in chromium)
            {
                string root = Path.Combine(local, b[1].Replace('/', Path.DirectorySeparatorChar));
                if (!Directory.Exists(root)) continue;
                foreach (var dir in Directory.GetDirectories(root))
                {
                    string p = Path.GetFileName(dir);
                    if (p != "Default" && !p.StartsWith("Profile ")) continue;
                    if (File.Exists(Path.Combine(dir, "Bookmarks")) || File.Exists(Path.Combine(dir, "History")))
                        found.Add(new Source { name = b[0] + " – " + p, folder = dir });
                }
            }
            string ff = Path.Combine(roaming, "Mozilla", "Firefox", "Profiles");
            if (Directory.Exists(ff))
                foreach (var dir in Directory.GetDirectories(ff))
                    if (File.Exists(Path.Combine(dir, "places.sqlite")))
                        found.Add(new Source { name = "Firefox – " + Path.GetFileName(dir), folder = dir, firefox = true });
            return found;
        }

        public static Imported Read(Source s, bool bookmarks, bool history)
        {
            var r = new Imported();
            if (!s.firefox)
            {
                if (bookmarks) Try(r, delegate { ChromiumBookmarks(Path.Combine(s.folder, "Bookmarks"), r.bookmarks); });
                if (history) Try(r, delegate
                {
                    WithCopy(Path.Combine(s.folder, "History"), delegate(string db)
                    {
                        Query(db, "SELECT url,title,last_visit_time FROM urls WHERE hidden=0 ORDER BY last_visit_time DESC LIMIT " + Limit,
                            r.history, t => t / 1000 - 11644473600000L);
                        Query(db, "SELECT url,title,last_visit_time FROM urls WHERE hidden=0 ORDER BY visit_count DESC LIMIT 60",
                            r.top, t => t / 1000 - 11644473600000L);
                    });
                });
            }
            else
            {
                Try(r, delegate
                {
                    WithCopy(Path.Combine(s.folder, "places.sqlite"), delegate(string db)
                    {
                        if (bookmarks) Query(db, "SELECT p.url,b.title,b.dateAdded FROM moz_bookmarks b JOIN moz_places p ON b.fk=p.id " +
                            "WHERE b.type=1 ORDER BY b.dateAdded LIMIT " + Limit, r.bookmarks, t => t / 1000);
                        if (history)
                        {
                            Query(db, "SELECT url,title,last_visit_date FROM moz_places WHERE last_visit_date IS NOT NULL " +
                                "ORDER BY last_visit_date DESC LIMIT " + Limit, r.history, t => t / 1000);
                            Query(db, "SELECT url,title,last_visit_date FROM moz_places WHERE last_visit_date IS NOT NULL " +
                                "ORDER BY visit_count DESC LIMIT 60", r.top, t => t / 1000);
                        }
                    });
                });
            }
            return r;
        }

        static void Try(Imported r, Action a)
        {
            try { a(); }
            catch (Exception e) { r.errors.Add(e.Message); }
        }

        static void ChromiumBookmarks(string file, List<Link> into)
        {
            if (!File.Exists(file)) return;
            var json = new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024, RecursionLimit = 500 };
            var top = json.DeserializeObject(File.ReadAllText(file, Encoding.UTF8)) as IDictionary<string, object>;
            object roots;
            if (top == null || !top.TryGetValue("roots", out roots)) return;
            foreach (var node in ((IDictionary<string, object>)roots).Values) Walk(node, into);
        }

        static void Walk(object node, List<Link> into)
        {
            var d = node as IDictionary<string, object>;
            if (d == null || into.Count >= Limit) return;
            object type, url, name, children;
            if (d.TryGetValue("type", out type) && "url".Equals(type) && d.TryGetValue("url", out url))
            {
                d.TryGetValue("name", out name);
                if (Nav.Allowed(url as string)) into.Add(new Link { url = (string)url, title = name as string ?? "" });
            }
            if (d.TryGetValue("children", out children) && children is IEnumerable)
                foreach (var c in (IEnumerable)children) Walk(c, into);
        }

        // The other browser may be running, so work on a temporary copy that is removed afterwards.
        static void WithCopy(string file, Action<string> use)
        {
            if (!File.Exists(file)) return;
            string dir = Path.Combine(Path.GetTempPath(), "yozora-import-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            try
            {
                string copy = Path.Combine(dir, "db");
                foreach (var suffix in new[] { "", "-wal", "-journal" })
                    if (File.Exists(file + suffix))
                        using (var from = new FileStream(file + suffix, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                        using (var to = File.Create(copy + suffix))
                            from.CopyTo(to);
                use(copy);
            }
            finally
            {
                try { Directory.Delete(dir, true); } catch (IOException) { }
            }
        }

        // SQLite as shipped with Windows 10/11 (winsqlite3.dll).
        const string Dll = "winsqlite3";
        [DllImport(Dll)] static extern int sqlite3_open_v2(byte[] file, out IntPtr db, int flags, IntPtr vfs);
        [DllImport(Dll)] static extern int sqlite3_prepare_v2(IntPtr db, byte[] sql, int length, out IntPtr statement, IntPtr tail);
        [DllImport(Dll)] static extern int sqlite3_step(IntPtr statement);
        [DllImport(Dll)] static extern IntPtr sqlite3_column_text(IntPtr statement, int column);
        [DllImport(Dll)] static extern int sqlite3_column_bytes(IntPtr statement, int column);
        [DllImport(Dll)] static extern long sqlite3_column_int64(IntPtr statement, int column);
        [DllImport(Dll)] static extern int sqlite3_finalize(IntPtr statement);
        [DllImport(Dll)] static extern int sqlite3_close(IntPtr db);

        static byte[] Utf8(string s) { return Encoding.UTF8.GetBytes(s + "\0"); }

        static string Text(IntPtr statement, int column)
        {
            IntPtr p = sqlite3_column_text(statement, column);
            if (p == IntPtr.Zero) return "";
            var bytes = new byte[sqlite3_column_bytes(statement, column)];
            Marshal.Copy(p, bytes, 0, bytes.Length);
            return Encoding.UTF8.GetString(bytes);
        }

        static void Query(string file, string sql, List<Link> into, Func<long, long> toMs)
        {
            IntPtr db, st = IntPtr.Zero;
            try
            {
                if (sqlite3_open_v2(Utf8(file), out db, 2 /* read-write, on our copy */, IntPtr.Zero) != 0)
                {
                    sqlite3_close(db);
                    throw new IOException("Could not open the database.");
                }
                try
                {
                    if (sqlite3_prepare_v2(db, Utf8(sql), -1, out st, IntPtr.Zero) != 0)
                        throw new IOException("Unknown database format.");
                    int code;
                    while ((code = sqlite3_step(st)) == 100)
                    {
                        string url = Text(st, 0);
                        if (Nav.Allowed(url)) into.Add(new Link { url = url, title = Text(st, 1), time = toMs(sqlite3_column_int64(st, 2)) });
                    }
                    if (code != 101) throw new IOException("The database could not be read completely.");
                }
                finally
                {
                    if (st != IntPtr.Zero) sqlite3_finalize(st);
                    sqlite3_close(db);
                }
            }
            catch (DllNotFoundException) { throw new IOException("Windows SQLite library is missing."); }
        }

        // Adds what is not there yet. Returns how many new bookmarks and history entries were added.
        public static int[] Merge(Data d, Imported r)
        {
            var have = new HashSet<string>();
            foreach (var l in d.bookmarks) have.Add(l.url);
            int b = 0, h = 0;
            foreach (var l in r.bookmarks) if (have.Add(l.url)) { d.bookmarks.Add(l); b++; }
            have.Clear();
            foreach (var l in d.history) have.Add(l.url);
            foreach (var l in r.history) if (have.Add(l.url)) { d.history.Add(l); h++; }
            d.history.Sort((x, y) => y.time.CompareTo(x.time));
            if (d.history.Count > Store.MaxHistory) d.history.RemoveRange(Store.MaxHistory, d.history.Count - Store.MaxHistory);

            var hosts = new HashSet<string>();
            foreach (var l in d.shortcuts) hosts.Add(new Uri(l.url).Host);
            foreach (var l in r.top)
            {
                if (d.shortcuts.Count >= 8) break;
                var u = new Uri(l.url);
                if (!hosts.Add(u.Host)) continue;
                string name = u.Host.StartsWith("www.") ? u.Host.Substring(4) : u.Host;
                d.shortcuts.Add(new Link { title = name, url = u.GetLeftPart(UriPartial.Authority) + "/" });
            }
            return new[] { b, h };
        }
    }
}
