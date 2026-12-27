// Builds the fake Brave and Firefox profiles for the importer test (port of fixture.py, no Python needed).
// Run from anywhere:  tests\Fixture.exe   then   tests\Tests.exe (from the source folder).
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

static class Fixture
{
    [DllImport("winsqlite3")] static extern int sqlite3_open_v2(byte[] file, out IntPtr db, int flags, IntPtr vfs);
    [DllImport("winsqlite3")] static extern int sqlite3_prepare_v2(IntPtr db, byte[] sql, int length, out IntPtr st, IntPtr tail);
    [DllImport("winsqlite3")] static extern int sqlite3_step(IntPtr st);
    [DllImport("winsqlite3")] static extern void sqlite3_reset(IntPtr st);
    [DllImport("winsqlite3")] static extern void sqlite3_bind_text(IntPtr st, int i, byte[] v, int n, IntPtr dest);
    [DllImport("winsqlite3")] static extern void sqlite3_bind_int64(IntPtr st, int i, long v);
    [DllImport("winsqlite3")] static extern int sqlite3_finalize(IntPtr st);
    [DllImport("winsqlite3")] static extern int sqlite3_close(IntPtr db);

    static byte[] Utf8(string s) { return Encoding.UTF8.GetBytes(s + "\0"); }

    class Db : IDisposable
    {
        public IntPtr handle;
        public Db(string file, bool create)
        {
            if (create && File.Exists(file)) File.Delete(file);
            int rc = sqlite3_open_v2(Utf8(file), out handle, 6 /* read-write | create */, IntPtr.Zero);
            if (rc != 0) throw new Exception("sqlite open failed: " + rc);
        }
        public void Exec(string sql)
        {
            IntPtr st;
            if (sqlite3_prepare_v2(handle, Utf8(sql), -1, out st, IntPtr.Zero) != 0)
                throw new Exception("prepare failed: " + sql);
            int code = sqlite3_step(st);
            sqlite3_finalize(st);
            if (code != 100 && code != 101) throw new Exception("step failed: " + code + " / " + sql);
        }
        public void Row(string sql, params object[] values)
        {
            IntPtr st;
            if (sqlite3_prepare_v2(handle, Utf8(sql), -1, out st, IntPtr.Zero) != 0)
                throw new Exception("prepare failed: " + sql);
            for (int i = 0; i < values.Length; i++)
            {
                int slot = i + 1;
                string s = values[i] as string;   // C# 5: no pattern matching
                if (s != null) sqlite3_bind_text(st, slot, Utf8(s), -1, IntPtr.Zero);
                else sqlite3_bind_int64(st, slot, Convert.ToInt64(values[i]));
            }
            int code = sqlite3_step(st);
            sqlite3_reset(st);
            if (code != 100 && code != 101) throw new Exception("insert failed: " + code);   // INSERT returns DONE
        }
        public void Dispose() { sqlite3_close(handle); }
    }

    static void Main()
    {
        // BaseDirectory is source\tests; Tests.exe reads tests/fixture relative to the source folder.
        string root = Path.GetFullPath(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "fixture"));
        if (Directory.Exists(root)) Directory.Delete(root, true);
        var brave = Path.Combine(root, "local", "BraveSoftware", "Brave-Browser", "User Data", "Default");
        var ff = Path.Combine(root, "roaming", "Mozilla", "Firefox", "Profiles", "abc.default");
        Directory.CreateDirectory(brave);
        Directory.CreateDirectory(ff);

        // Brave bookmarks (same content as fixture.py; ü/ß written via \u escapes in the JSON text)
        string json = "{\"roots\":{\"bookmark_bar\":{\"type\":\"folder\",\"children\":[" +
            "{\"type\":\"url\",\"name\":\"Gr\u00fc\u00dfe\",\"url\":\"https://a.example/\"}," +
            "{\"type\":\"folder\",\"children\":[{\"type\":\"url\",\"name\":\"B\",\"url\":\"https://b.example/x\"}]}," +
            "{\"type\":\"url\",\"name\":\"bad\",\"url\":\"javascript:alert(1)\"}]}}}";
        File.WriteAllText(Path.Combine(brave, "Bookmarks"), json, new UTF8Encoding(false));

        using (var db = new Db(Path.Combine(brave, "History"), true))
        {
            db.Exec("create table urls(url text,title text,visit_count int,last_visit_time int,hidden int)");
            Func<long, long> ct = ms => (ms + 11644473600000L) * 1000;   // chromium epoch -> unix micros
            db.Row("insert into urls values(?,?,?,?,?)", "https://a.example/", "A", 9L, ct(1700000000000L), 0L);
            db.Row("insert into urls values(?,?,?,?,?)", "https://c.example/", "C", 2L, ct(1600000000000L), 0L);
            db.Row("insert into urls values(?,?,?,?,?)", "https://hidden.example/", "H", 1L, ct(1L), 1L);
        }

        using (var db = new Db(Path.Combine(ff, "places.sqlite"), true))
        {
            db.Exec("create table moz_places(id integer primary key,url text,title text,visit_count int,last_visit_date int)");
            db.Exec("create table moz_bookmarks(fk int,title text,dateAdded int,type int)");
            db.Row("insert into moz_places values(1,?,?,?,?)", "https://f.example/", "F", 3L, 1650000000000000L);
            db.Row("insert into moz_bookmarks values(?,?,?,?)", 1L, "F", 1650000000000000L, 1L);
        }

        Console.WriteLine("Fixture written to tests/fixture (Brave + Firefox).");
    }
}