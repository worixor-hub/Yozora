// Ad and tracker blocking with Adblock Plus style filter lists (the common subset).
using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;

namespace Yozora
{
    [Flags]
    public enum Kind
    {
        Script = 1, Image = 2, Style = 4, Xhr = 8, Frame = 16, Font = 32, Media = 64, Socket = 128, Ping = 256, Other = 512,
        All = 1023
    }

    public class Blocker
    {
        class Rule
        {
            public string pattern;
            public Kind kinds = Kind.All;
            public int party;                 // 0 any, 1 third-party only, -1 first-party only
            public string[] on, notOn;
            Regex regex;

            public bool Matches(string url, string pageHost, bool third, Kind kind)
            {
                if ((kinds & kind) == 0) return false;
                if (party == 1 && !third) return false;
                if (party == -1 && third) return false;
                if (on != null && !HostIn(pageHost, on)) return false;
                if (notOn != null && HostIn(pageHost, notOn)) return false;
                if (pattern == null) return true;   // plain ||domain^ rule, already matched by host
                if (regex == null) regex = new Regex(ToRegex(pattern), RegexOptions.CultureInvariant);
                return regex.IsMatch(url);
            }
        }

        class Index
        {
            readonly Dictionary<string, List<Rule>> hosts = new Dictionary<string, List<Rule>>();
            readonly Dictionary<string, List<Rule>> tokens = new Dictionary<string, List<Rule>>();
            readonly List<Rule> rest = new List<Rule>();

            static void Put(Dictionary<string, List<Rule>> d, string key, Rule r)
            {
                List<Rule> list;
                if (!d.TryGetValue(key, out list)) d[key] = list = new List<Rule>(1);
                list.Add(r);
            }

            public void Add(string pattern, Rule r)
            {
                var m = HostRule.Match(pattern);
                if (m.Success) { Put(hosts, m.Groups[1].Value, r); return; }
                r.pattern = pattern;
                string best = "";
                foreach (Match t in Token.Matches(pattern))
                {
                    int end = t.Index + t.Length;
                    // Only tokens that must appear whole in the URL may be used as index keys.
                    bool left = t.Index > 0 && pattern[t.Index - 1] != '*';
                    bool right = end < pattern.Length && pattern[end] != '*';
                    if (left && right && t.Length > best.Length && t.Value != "http" && t.Value != "https" && t.Value != "www") best = t.Value;
                }
                if (best.Length > 0) Put(tokens, best, r); else rest.Add(r);
            }

            public bool Any(string url, string host, List<string> urlTokens, string pageHost, bool third, Kind kind)
            {
                List<Rule> list;
                for (string h = host; h.Length > 0; h = Parent(h))
                    if (hosts.TryGetValue(h, out list))
                        foreach (var r in list) if (r.Matches(url, pageHost, third, kind)) return true;
                foreach (var t in urlTokens)
                    if (tokens.TryGetValue(t, out list))
                        foreach (var r in list) if (r.Matches(url, pageHost, third, kind)) return true;
                foreach (var r in rest) if (r.Matches(url, pageHost, third, kind)) return true;
                return false;
            }
        }

        static readonly Regex HostRule = new Regex(@"^\|\|([a-z0-9.-]+)\^$");
        static readonly Regex Token = new Regex(@"[a-z0-9%]{3,}");
        static readonly Regex Options = new Regex(@"^~?[a-z0-9_-]+(=[^,]*)?(,~?[a-z0-9_-]+(=[^,]*)?)*$");

        readonly Index block = new Index(), allow = new Index();
        readonly List<string> generic = new List<string>();
        readonly Dictionary<string, List<string>> specific = new Dictionary<string, List<string>>();
        readonly Dictionary<string, HashSet<string>> unhide = new Dictionary<string, HashSet<string>>();
        readonly List<string> pageAllow = new List<string>(), noHide = new List<string>();
        public int Rules;

        public static Blocker Load(IEnumerable<string> files)
        {
            var b = new Blocker();
            foreach (var f in files)
                if (File.Exists(f))
                    foreach (var line in File.ReadLines(f, Encoding.UTF8)) b.Add(line);
            return b;
        }

        public void Add(string raw)
        {
            string line = raw.Trim();
            if (line.Length < 3 || line[0] == '!' || line[0] == '[') return;
            if (line.Contains("#?#") || line.Contains("#$#")) return;
            int hide = line.IndexOf("##", StringComparison.Ordinal), show = line.IndexOf("#@#", StringComparison.Ordinal);
            if (hide >= 0 || show >= 0) { Cosmetic(line, show >= 0 ? show : hide, show >= 0); return; }

            bool exception = line.StartsWith("@@");
            if (exception) line = line.Substring(2);
            var rule = new Rule();
            int dollar = line.LastIndexOf('$');
            if (dollar >= 0 && Options.IsMatch(line.Substring(dollar + 1)))
            {
                Kind wanted = 0, unwanted = 0;
                foreach (var o in line.Substring(dollar + 1).Split(','))
                {
                    bool not = o.StartsWith("~");
                    string name = not ? o.Substring(1) : o;
                    Kind k = KindOf(name);
                    if (k != 0) { if (not) unwanted |= k; else wanted |= k; }
                    else if (name == "third-party") rule.party = not ? -1 : 1;
                    else if (name.StartsWith("domain=")) Domains(name.Substring(7).Split('|'), out rule.on, out rule.notOn);
                    else if (exception && (name == "document" || name == "elemhide"))
                    {
                        var m = Regex.Match(line.Substring(0, dollar), @"^\|\|([a-z0-9.-]+)\^?");
                        if (m.Success) (name == "document" ? pageAllow : noHide).Add(m.Groups[1].Value);
                        return;
                    }
                    else if (name != "match-case") return;   // unsupported option: skip the whole rule
                }
                rule.kinds = (wanted != 0 ? wanted : Kind.All) & ~unwanted;
                line = line.Substring(0, dollar);
            }
            if (line.Length < 3 || (line.StartsWith("/") && line.EndsWith("/"))) return;   // raw regex rules are skipped
            (exception ? allow : block).Add(line.ToLowerInvariant(), rule);
            Rules++;
        }

        void Cosmetic(string line, int at, bool exception)
        {
            string selector = line.Substring(at + (exception ? 3 : 2));
            if (selector.Length == 0 || selector.IndexOfAny(new[] { '{', '}' }) >= 0 || selector.StartsWith("+js")
                || selector.Contains(":-abp-") || selector.Contains(":has-text")) return;
            string domains = line.Substring(0, at);
            if (domains.Length == 0) { if (!exception) { generic.Add(selector); Rules++; } return; }
            foreach (var d in domains.Split(','))
            {
                if (d.StartsWith("~")) continue;
                if (exception)
                {
                    HashSet<string> set;
                    if (!unhide.TryGetValue(d, out set)) unhide[d] = set = new HashSet<string>();
                    set.Add(selector);
                }
                else
                {
                    List<string> list;
                    if (!specific.TryGetValue(d, out list)) specific[d] = list = new List<string>();
                    list.Add(selector);
                    Rules++;
                }
            }
        }

        static void Domains(string[] all, out string[] on, out string[] notOn)
        {
            var a = new List<string>();
            var n = new List<string>();
            foreach (var d in all) if (d.StartsWith("~")) n.Add(d.Substring(1)); else a.Add(d);
            on = a.Count > 0 ? a.ToArray() : null;
            notOn = n.Count > 0 ? n.ToArray() : null;
        }

        static Kind KindOf(string s)
        {
            switch (s)
            {
                case "script": return Kind.Script;
                case "image": return Kind.Image;
                case "stylesheet": return Kind.Style;
                case "xmlhttprequest": return Kind.Xhr;
                case "subdocument": return Kind.Frame;
                case "font": return Kind.Font;
                case "media": return Kind.Media;
                case "websocket": return Kind.Socket;
                case "ping": return Kind.Ping;
                case "object": case "other": return Kind.Other;
                default: return 0;
            }
        }

        static string ToRegex(string p)
        {
            var sb = new StringBuilder();
            int start = 0, end = p.Length;
            if (p.StartsWith("||")) { sb.Append(@"^[a-z-]+://([^/?#]*\.)?"); start = 2; }
            else if (p.StartsWith("|")) { sb.Append('^'); start = 1; }
            bool anchorEnd = end > start && p[end - 1] == '|';
            if (anchorEnd) end--;
            for (int i = start; i < end; i++)
            {
                if (p[i] == '*') sb.Append(".*");
                else if (p[i] == '^') sb.Append(@"([^a-z0-9_.%-]|$)");
                else sb.Append(Regex.Escape(p[i].ToString()));
            }
            if (anchorEnd) sb.Append('$');
            return sb.ToString();
        }

        static string Parent(string host)
        {
            int i = host.IndexOf('.');
            return i < 0 ? "" : host.Substring(i + 1);
        }

        static bool HostIn(string host, IEnumerable<string> domains)
        {
            foreach (var d in domains)
                if (host == d || host.EndsWith("." + d, StringComparison.Ordinal)) return true;
            return false;
        }

        // "a.b.example.co.uk" -> "example.co.uk". A heuristic, not the full public suffix list.
        public static string Site(string host)
        {
            var p = host.Split('.');
            if (p.Length <= 2) return host;
            int n = p[p.Length - 1].Length == 2 && p[p.Length - 2].Length <= 3 ? 3 : 2;
            return string.Join(".", p, p.Length - n, n);
        }

        public bool ShouldBlock(string url, string pageHost, Kind kind)
        {
            Uri u;
            if (!Uri.TryCreate(url, UriKind.Absolute, out u)) return false;
            if (u.Scheme != "http" && u.Scheme != "https" && u.Scheme != "ws" && u.Scheme != "wss") return false;
            string lower = u.AbsoluteUri.ToLowerInvariant(), host = u.Host.ToLowerInvariant();
            pageHost = (pageHost ?? "").ToLowerInvariant();
            if (HostIn(pageHost, pageAllow)) return false;
            bool third = pageHost.Length > 0 && Site(host) != Site(pageHost);
            var tokens = new List<string>();
            foreach (Match m in Token.Matches(lower)) tokens.Add(m.Value);
            return block.Any(lower, host, tokens, pageHost, third, kind)
                && !allow.Any(lower, host, tokens, pageHost, third, kind);
        }

        // CSS that hides ad boxes on a page. One rule per selector, so a bad one only breaks itself.
        public string Css(string host)
        {
            host = (host ?? "").ToLowerInvariant();
            if (HostIn(host, pageAllow) || HostIn(host, noHide)) return "";
            var off = new HashSet<string>();
            var mine = new List<string>();
            for (string h = host; h.Length > 0; h = Parent(h))
            {
                HashSet<string> set;
                List<string> list;
                if (unhide.TryGetValue(h, out set)) off.UnionWith(set);
                if (specific.TryGetValue(h, out list)) mine.AddRange(list);
            }
            var sb = new StringBuilder();
            foreach (var group in new[] { generic, mine })
                foreach (var s in group)
                    if (!off.Contains(s)) sb.Append(s).Append("{display:none!important}\n");
            return sb.ToString();
        }
    }
}
