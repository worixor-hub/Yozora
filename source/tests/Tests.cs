using System;
using System.IO;
using Yozora;
static class Tests
{
    static int failed, run;
    static void Eq(object expected, object actual, string what)
    {
        run++;
        if (!Equals(expected, actual)) { failed++; Console.WriteLine("FAIL " + what + ": expected " + expected + ", got " + actual); }
    }
    static void AdBlock()
    {
        var b = new Blocker();
        foreach (var l in new[] { "||ads.example^", "/banner/*/ad.", "||track.example^$third-party", "||cdn.example^$script,domain=news.example|~sport.news.example",
            "@@||ads.example/allowed^", "@@||friendly.example^$document", "##.ad-box", "site.example##.promo", "site.example#@#.ad-box" })
            b.Add(l);
        Func<string, string, Kind, bool> hit = b.ShouldBlock;
        Eq(true, hit("https://ads.example/x.js", "page.example", Kind.Script), "host rule");
        Eq(true, hit("https://sub.ads.example/x.js", "page.example", Kind.Script), "subdomain");
        Eq(false, hit("https://notads.example/x.js", "page.example", Kind.Script), "similar host");
        Eq(false, hit("https://ads.example/allowed/x.js", "page.example", Kind.Script), "exception");
        Eq(true, hit("https://x.example/banner/1/ad.png", "page.example", Kind.Image), "path rule");
        Eq(true, hit("https://track.example/p", "page.example", Kind.Ping), "third party");
        Eq(false, hit("https://track.example/p", "track.example", Kind.Ping), "first party");
        Eq(true, hit("https://cdn.example/a.js", "news.example", Kind.Script), "domain option");
        Eq(false, hit("https://cdn.example/a.js", "sport.news.example", Kind.Script), "excluded domain");
        Eq(false, hit("https://cdn.example/a.png", "news.example", Kind.Image), "type option");
        Eq(false, hit("https://ads.example/x.js", "friendly.example", Kind.Script), "page allowlist");
        Eq(true, b.Css("other.example").Contains(".ad-box"), "generic cosmetic");
        Eq(true, b.Css("site.example").Contains(".promo"), "site cosmetic");
        Eq(false, b.Css("site.example").Contains(".ad-box"), "cosmetic exception");

        var files = new[] { "easylist.txt", "easyprivacy.txt", "easylist-germany.txt" };
        var clock = System.Diagnostics.Stopwatch.StartNew();
        var real = Blocker.Load(Array.ConvertAll(files, f => Path.Combine("filters", f)));
        Console.WriteLine("real lists: " + real.Rules + " rules, loaded in " + clock.ElapsedMilliseconds + " ms");
        Eq(true, real.Rules > 50000, "real lists load");
        Eq(true, real.ShouldBlock("https://securepubads.g.doubleclick.net/tag/js/gpt.js", "example.org", Kind.Script), "doubleclick");
        Eq(true, real.ShouldBlock("https://www.google-analytics.com/analytics.js", "example.org", Kind.Script), "analytics");
        foreach (var ok in new[] { "https://en.wikipedia.org/static/images/logo.png", "https://news.ycombinator.com/news.css", "https://www.youtube.com/s/player/abc/base.js" })
            Eq(false, real.ShouldBlock(ok, new Uri(ok).Host, Kind.Script), "not blocked: " + ok);
        clock.Restart();
        for (int i = 0; i < 1000; i++) real.ShouldBlock("https://www.example.org/assets/app." + i + ".js?v=1", "example.org", Kind.Script);
        Console.WriteLine("1000 checks: " + clock.ElapsedMilliseconds + " ms");
    }

    // Needs tests/fixture (made by tests/fixture.py).
    static void Importer()
    {
        string root = Path.Combine("tests", "fixture");
        var found = Import.Find(Path.Combine(root, "local"), Path.Combine(root, "roaming"));
        Eq(2, found.Count, "sources found");
        var data = new Data();
        foreach (var src in found)
        {
            var r = Import.Read(src, true, true);
            Eq(0, r.errors.Count, "no errors " + src.name + (r.errors.Count > 0 ? " " + r.errors[0] : ""));
            var n = Import.Merge(data, r);
            Eq(src.firefox ? 1 : 2, n[0], "new bookmarks " + src.name);
            Eq(src.firefox ? 1 : 2, n[1], "new history " + src.name);
            Eq(0, Import.Merge(data, r)[0], "no duplicates");
        }
        Eq("Grüße", data.bookmarks[0].title, "unicode title");
        Eq(1700000000000L, data.history.Find(l => l.url == "https://a.example/").time, "chromium time");
        Eq(true, data.shortcuts.Count > 0 && data.shortcuts.Count <= 8, "home shortcuts");
    }

    static int Main()
    {
        Eq("https://example.com/", Nav.Resolve("example.com", "ddg"), "host");
        Eq("http://localhost:3000/", Nav.Resolve("localhost:3000", "ddg"), "localhost");
        Eq("https://duckduckgo.com/?q=hello%20world", Nav.Resolve("hello world", "ddg"), "search");
        Eq("https://www.youtube.com/results?search_query=lofi", Nav.Resolve("!yt lofi", "ddg"), "bang");
        foreach (var bad in new[] { "javascript:alert(1)", "file:///C:/x", "data:text/html,x", "https://user:pw@example.com", "https://yozora.invalid/app.html",
            "https://media.yozora.invalid/a.png", "https://YOZORA.invalid./", "" })
            Eq(null, Nav.Resolve(bad, "ddg"), "blocked " + bad);
        Eq(false, Nav.Allowed("ms-settings:foo"), "external scheme");
        Eq(true, Nav.IsPlainHttp("http://example.com"), "plain http");
        Eq(false, Nav.IsPlainHttp("http://127.0.0.1:8000"), "loopback");
        Eq("https://example.com/a?b=1", Nav.ToHttps("http://example.com/a?b=1"), "upgrade");

        string dir = Path.Combine(Path.GetTempPath(), "yz-test-" + Guid.NewGuid());
        var s = new Store(dir);
        for (int i = 0; i < Store.MaxHistory + 100; i++) s.Visit("https://example.com/" + i, "t" + i);
        Eq(Store.MaxHistory, s.Data.history.Count, "history limit");
        s.Data.notes = "Grüße"; s.Data.settings.lang = "de";
        Store.Toggle(s.Data.bookmarks, "https://a.example/", "a");
        s.Save(); s.Save();
        var r = new Store(dir);
        Eq("Grüße", r.Data.notes, "notes"); Eq("de", r.Data.settings.lang, "lang"); Eq(1, r.Data.bookmarks.Count, "bookmark");
        Eq(false, Store.Toggle(r.Data.bookmarks, "https://a.example/", "a"), "toggle off");
        File.WriteAllText(Path.Combine(dir, "data.json"), "{broken");
        Eq(0, new Store(dir).Data.bookmarks.Count, "corrupt file starts clean");
        Eq(1, Directory.GetFiles(dir, "*.broken-*").Length, "corrupt file kept");
        Directory.Delete(dir, true);
        AdBlock();
        Importer();
        Console.WriteLine((run - failed) + "/" + run + " passed");
        return failed;
    }
}
