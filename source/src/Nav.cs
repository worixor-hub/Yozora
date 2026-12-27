// Pure address-bar logic (no Windows types, so it can be unit tested).
using System;
using System.Collections.Generic;
using System.Text.RegularExpressions;

namespace Yozora
{
    public static class Nav
    {
        public static readonly Dictionary<string, string> Engines = new Dictionary<string, string>
        {
            { "ddg", "https://duckduckgo.com/?q=" },
            { "google", "https://www.google.com/search?q=" },
            { "bing", "https://www.bing.com/search?q=" },
            { "startpage", "https://www.startpage.com/do/search?q=" }
        };

        static readonly Dictionary<string, string> Bangs = new Dictionary<string, string>
        {
            { "!ddg", "https://duckduckgo.com/?q=" },
            { "!g", "https://www.google.com/search?q=" },
            { "!yt", "https://www.youtube.com/results?search_query=" },
            { "!w", "https://en.wikipedia.org/wiki/Special:Search?search=" }
        };

        public const string InternalHost = "yozora.invalid";
        public const string MediaHost = "media.yozora.invalid";

        // Returns an http(s) URL for the typed text, or null if it must not be opened.
        public static string Resolve(string input, string engine)
        {
            string s = (input ?? "").Trim();
            if (s.Length == 0 || s.Length > 8000) return null;

            int space = s.IndexOf(' ');
            string bang;
            if (space > 0 && Bangs.TryGetValue(s.Substring(0, space).ToLowerInvariant(), out bang))
                return bang + Uri.EscapeDataString(s.Substring(space + 1).Trim());

            if (Regex.IsMatch(s, @"^(javascript|data|file|vbscript|about|edge|chrome):", RegexOptions.IgnoreCase))
                return null;

            if (Regex.IsMatch(s, @"^https?://", RegexOptions.IgnoreCase))
                return Allowed(s) ? new Uri(s).AbsoluteUri : null;

            bool looksLikeHost = space < 0 && Regex.IsMatch(s,
                @"^(localhost|\d{1,3}(\.\d{1,3}){3}|([\p{L}\p{N}-]+\.)+(\p{L}{2,}|xn--[a-z0-9-]+))(:\d{1,5})?([/?#].*)?$",
                RegexOptions.IgnoreCase);
            if (looksLikeHost)
            {
                bool local = s.StartsWith("localhost", StringComparison.OrdinalIgnoreCase) || s.StartsWith("127.");
                string url = (local ? "http://" : "https://") + s;
                return Allowed(url) ? new Uri(url).AbsoluteUri : null;
            }

            string prefix;
            if (engine == null || !Engines.TryGetValue(engine, out prefix)) prefix = Engines["ddg"];
            return prefix + Uri.EscapeDataString(s);
        }

        // What a website tab is allowed to load as a top-level page.
        public static bool Allowed(string url)
        {
            Uri u;
            if (!Uri.TryCreate(url, UriKind.Absolute, out u)) return false;
            if (u.Scheme != Uri.UriSchemeHttp && u.Scheme != Uri.UriSchemeHttps) return false;
            if (u.UserInfo.Length > 0) return false;
            string host = u.Host.TrimEnd('.').ToLowerInvariant();
            return host != InternalHost && !host.EndsWith("." + InternalHost);
        }

        public static bool IsPlainHttp(string url)
        {
            Uri u;
            return Uri.TryCreate(url, UriKind.Absolute, out u) && u.Scheme == Uri.UriSchemeHttp && !u.IsLoopback;
        }

        public static string ToHttps(string url)
        {
            var b = new UriBuilder(url);
            if (b.Port == 80) b.Port = -1;
            b.Scheme = Uri.UriSchemeHttps;
            return b.Uri.AbsoluteUri;
        }
    }
}
