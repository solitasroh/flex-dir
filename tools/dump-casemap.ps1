# Dumps the .NET invariant case tables flexdir-core needs, and a verification list for its tests.
#
#   pwsh -NoProfile -File tools/dump-casemap.ps1
#
# Writes (LF, UTF-8 without BOM):
#   crates/flexdir-core/src/text/casemap_table.rs   UPPER, LOWER, FOLD as non-identity ranges
#   crates/flexdir-core/tests/data/casemap_samples.txt
#
# UPPER = string.ToUpperInvariant (folder keys, group labels), LOWER = string.ToLowerInvariant
# (extensions), FOLD = what StringComparison.OrdinalIgnoreCase compares. They are measured
# separately because .NET does not use one table for all three.
#
# The script stops on the first broken assumption the Rust side relies on.
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text;

public static class CaseDump
{
    const StringComparison OIC = StringComparison.OrdinalIgnoreCase;
    const int Max = 0x10FFFF;

    public static int[] Upper, Lower, Fold;
    public static List<string> Notes = new List<string>();

    static bool IsSurrogate(int cp) { return cp >= 0xD800 && cp <= 0xDFFF; }
    static string S(int cp) { return char.ConvertFromUtf32(cp); }
    static int Cp(string s) { return char.ConvertToUtf32(s, 0); }

    static void Check(bool ok, string what)
    {
        if (!ok) throw new Exception("assumption broken: " + what);
    }

    public static void Build()
    {
        Upper = new int[Max + 1];
        Lower = new int[Max + 1];
        Fold = new int[Max + 1];

        var casing = typeof(string).Assembly.GetType("System.Globalization.OrdinalCasing");
        Check(casing != null, "System.Globalization.OrdinalCasing exists");
        var toUpper = casing.GetMethod("ToUpper", BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Static,
            null, new[] { typeof(char) }, null);
        Check(toUpper != null, "OrdinalCasing.ToUpper(char) exists");
        var ordinalUpper = (Func<char, char>)Delegate.CreateDelegate(typeof(Func<char, char>), toUpper);

        // Compare returns the raw difference of the folded units; proven below against ordinalUpper.
        Check(string.Compare("a", "c", OIC) == -2, "OrdinalIgnoreCase returns the folded difference");

        string supplementaryBase = S(0x10000);
        for (int cp = 0; cp <= Max; cp++)
        {
            if (IsSurrogate(cp))
            {
                Upper[cp] = Lower[cp] = Fold[cp] = cp;
                continue;
            }
            string s = S(cp);
            string u = s.ToUpperInvariant();
            string l = s.ToLowerInvariant();
            Check(u.Length == s.Length && l.Length == s.Length, "length kept U+" + cp.ToString("X4"));
            Upper[cp] = Cp(u);
            Lower[cp] = Cp(l);

            if (cp <= 0xFFFF)
            {
                char c = (char)cp;
                Check(char.ToUpperInvariant(c) == u[0], "char/string ToUpperInvariant agree U+" + cp.ToString("X4"));
                Check(char.ToLowerInvariant(c) == l[0], "char/string ToLowerInvariant agree U+" + cp.ToString("X4"));
                Fold[cp] = ordinalUpper(c);
                Check(string.Compare(s, "\0", OIC) == Fold[cp], "OIC difference = OrdinalCasing.ToUpper U+" + cp.ToString("X4"));
            }
            else
            {
                Fold[cp] = 0x10000 + string.Compare(s, supplementaryBase, OIC);
                Check(Fold[cp] > 0xFFFF && Fold[cp] <= Max, "supplementary fold stays supplementary U+" + cp.ToString("X5"));
                Check(string.Compare(s, S(Fold[cp]), OIC) == 0, "supplementary fold is OIC-equal U+" + cp.ToString("X5"));
            }
            Check(!IsSurrogate(Upper[cp]) && !IsSurrogate(Lower[cp]) && !IsSurrogate(Fold[cp]), "no mapping into surrogates");
            Check((cp <= 0xFFFF) == (Upper[cp] <= 0xFFFF) && (cp <= 0xFFFF) == (Lower[cp] <= 0xFFFF)
                && (cp <= 0xFFFF) == (Fold[cp] <= 0xFFFF), "plane kept U+" + cp.ToString("X4"));
        }

        // Lets a pre-folded key be compared without folding it again.
        for (int cp = 0; cp <= Max; cp++)
            Check(Fold[Fold[cp]] == Fold[cp], "fold is idempotent U+" + cp.ToString("X4"));

        for (int c = 0; c < 0xFFFF; c++)
        {
            int got = Math.Sign(string.Compare(((char)c).ToString(), ((char)(c + 1)).ToString(), OIC));
            Check(got == Math.Sign(Fold[c] - Fold[c + 1]), "adjacent OIC sign U+" + c.ToString("X4"));
        }
    }

    public static int[] Get(string name)
    {
        return name == "UPPER" ? Upper : name == "LOWER" ? Lower : Fold;
    }

    public static int CountNonIdentity(int[] map)
    {
        int n = 0;
        for (int cp = 0; cp <= Max; cp++) if (map[cp] != cp) n++;
        return n;
    }

    public static List<int> Differences(int[] a, int[] b)
    {
        var list = new List<int>();
        for (int cp = 0; cp <= Max; cp++) if (a[cp] != b[cp]) list.Add(cp);
        return list;
    }

    // Consecutive code points with the same delta merge into one (first, last, delta) row.
    public static string Ranges(string name, out int rows)
    {
        int[] map = Get(name);
        var sb = new StringBuilder();
        rows = 0;
        int cp = 0;
        while (cp <= Max)
        {
            int delta = map[cp] - cp;
            if (delta == 0) { cp++; continue; }
            int last = cp;
            while (last + 1 <= Max && map[last + 1] - (last + 1) == delta) last++;
            sb.AppendFormat("    (0x{0:X4}, 0x{1:X4}, {2}),\n", cp, last, delta);
            rows++;
            cp = last + 1;
        }
        return sb.ToString();
    }

    static string Units(string s)
    {
        var parts = new string[s.Length];
        for (int i = 0; i < s.Length; i++) parts[i] = ((int)s[i]).ToString("X4");
        return string.Join(".", parts);
    }

    static string Unit(int u) { return ((char)u).ToString(); }

    public static string Samples(string header)
    {
        var rnd = new Random(20261128);
        var sb = new StringBuilder(header);

        var whitespace = new List<string>();
        for (int c = 0; c <= 0xFFFF; c++) if (char.IsWhiteSpace((char)c)) whitespace.Add(c.ToString("X4"));
        sb.Append("W ").Append(string.Join(" ", whitespace)).Append('\n');

        var mapped = new List<string>();
        int[] boundary = {
            0x0000, 0x0041, 0x005A, 0x005F, 0x0061, 0x007A, 0x007F, 0x0080, 0x00B5, 0x00DF, 0x00E0, 0x00FF,
            0x0130, 0x0131, 0x0149, 0x017F, 0x01C4, 0x01C5, 0x01C6, 0x0345, 0x03C2, 0x1E9E, 0x2126, 0x212A,
            0x212B, 0x10D0, 0x1C90, 0x13A0, 0xAB70, 0xA7C0, 0xFF21, 0xFF41, 0xD7FF, 0xD800, 0xDBFF, 0xDC00,
            0xDFFF, 0xE000, 0xFFFF, 0xAC00, 0x3131,
        };
        foreach (int c in boundary) mapped.Add(Unit(c));
        for (int i = 0; i < 10000; i++) mapped.Add(Unit(rnd.Next(0, 0x10000)));
        for (int cp = 0x10000; cp <= Max; cp++)
            if (Upper[cp] != cp || Lower[cp] != cp || Fold[cp] != cp) mapped.Add(S(cp));
        mapped.Add(S(0x1F600));
        mapped.Add(S(0x10FFFF));
        foreach (string s in mapped)
            sb.Append("M ").Append(Units(s)).Append(' ').Append(Units(s.ToUpperInvariant()))
              .Append(' ').Append(Units(s.ToLowerInvariant())).Append('\n');

        var pairs = new List<string[]>();
        string[][] fixedPairs = {
            new[] { "atmp", "_tmp" }, new[] { "apple", "Banana" }, new[] { "README", "readme" },
            new[] { "file", "file2" }, new[] { "abc", "ABC" }, new[] { "ſ", "S" }, new[] { "ſ", "s" },
            new[] { "ı", "I" }, new[] { "İ", "i" }, new[] { "K", "k" }, new[] { "µ", "Μ" },
            new[] { "ß", "ẞ" }, new[] { "𐐨", "𐐀" }, new[] { "𐐨", "\uD801" },
            new[] { "𐐨", "\uD801x" }, new[] { "\uD801", "\uDC00" }, new[] { "\uDC00", "\uD800" },
            new[] { "𐐨a", "𐐀A" }, new[] { "￿", "𐀀" },
            new[] { "", "𐀀" }, new[] { "", "\uD800" }, new[] { "𐀀", "\uD800" },
            new[] { "𐀀", "\uDC00" }, new[] { "x�", "x😀" },
        };
        pairs.AddRange(fixedPairs);
        for (int c = 0; c <= 0xFFFF; c++)
            if (Fold[c] != Upper[c]) pairs.Add(new[] { Unit(c), Unit(Upper[c]) });
        for (int cp = 0x10000; cp <= Max; cp++)
            if (Fold[cp] != cp) pairs.Add(new[] { S(cp), S(Fold[cp]) });

        // Mostly case variants and neighbours: uniform pairs would decide on the first unit.
        var pool = new List<int>();
        for (int c = 0; c <= 0xFFFF; c++) if (Fold[c] != c || Upper[c] != c || Lower[c] != c) pool.Add(c);
        Func<string> piece = () =>
        {
            int r = rnd.Next(10);
            if (r < 6) return Unit(pool[rnd.Next(pool.Count)]);
            if (r < 8) return Unit(rnd.Next(0, 0x10000));
            if (r < 9) return Unit(0x41 + rnd.Next(58));
            return S(0x10400 + rnd.Next(0x50));
        };
        Func<string, string> variant = s =>
        {
            var b = new StringBuilder();
            foreach (char ch in s)
            {
                int r = rnd.Next(5);
                b.Append(r == 0 ? (char)Upper[ch] : r == 1 ? (char)Lower[ch] : r == 2 ? (char)Fold[ch] : ch);
            }
            return b.ToString();
        };
        for (int i = 0; i < 6000; i++)
        {
            var a = new StringBuilder();
            int len = 1 + rnd.Next(4);
            for (int k = 0; k < len; k++) a.Append(piece());
            string x = a.ToString();
            string y = rnd.Next(4) == 0 ? x + piece() : variant(x);
            if (rnd.Next(3) == 0) y = y.Substring(0, rnd.Next(y.Length + 1)) + piece();
            pairs.Add(new[] { x, y });
        }
        foreach (var p in pairs)
            sb.Append("C ").Append(Units(p[0])).Append(' ').Append(Units(p[1])).Append(' ')
              .Append(Math.Sign(string.Compare(p[0], p[1], OIC))).Append('\n');
        return sb.ToString();
    }
}
'@

$root = (Resolve-Path "$PSScriptRoot/..").Path.Replace('\', '/')
$runtime = [System.Runtime.InteropServices.RuntimeInformation]::FrameworkDescription
$os = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription
$icu = [System.Diagnostics.Process]::GetCurrentProcess().Modules |
    Where-Object { $_.ModuleName -match '^icu' } |
    ForEach-Object { "$($_.ModuleName) $($_.FileVersionInfo.FileVersion)" }
$icuText = if ($icu) { $icu -join ', ' } else { 'no ICU module loaded (NLS or invariant mode)' }
$source = "$runtime on $os, $icuText"

[CaseDump]::Build()

$counts = @{}
foreach ($name in 'UPPER', 'LOWER', 'FOLD') { $counts[$name] = [CaseDump]::CountNonIdentity([CaseDump]::Get($name)) }
$foldVsUpper = [CaseDump]::Differences([CaseDump]::Fold, [CaseDump]::Upper)
$diffText = ($foldVsUpper | ForEach-Object { 'U+{0:X4}' -f $_ }) -join ' '

$rs = [System.Text.StringBuilder]::new()
[void]$rs.Append("// Generated by tools/dump-casemap.ps1 from $source. Do not edit.`n")
[void]$rs.Append("// Rows are (first, last, delta) over code points whose mapping is not the identity.`n")
[void]$rs.Append("// FOLD differs from UPPER at: $diffText`n")
foreach ($name in 'UPPER', 'LOWER', 'FOLD') {
    $rows = 0
    $body = [CaseDump]::Ranges($name, [ref]$rows)
    [void]$rs.Append("`n// $($counts[$name]) code points in $rows rows.`n")
    [void]$rs.Append("pub(super) static ${name}: &[(u32, u32, i32)] = &[`n")
    [void]$rs.Append($body)
    [void]$rs.Append("];`n")
}

$utf8 = [System.Text.UTF8Encoding]::new($false)
$tablePath = "$root/crates/flexdir-core/src/text/casemap_table.rs"
$samplesPath = "$root/crates/flexdir-core/tests/data/casemap_samples.txt"
[void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($tablePath))
[void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($samplesPath))
[System.IO.File]::WriteAllText($tablePath, $rs.ToString(), $utf8)

$header = "# Generated by tools/dump-casemap.ps1 from $source.`n" +
    "# W = BMP units for which char.IsWhiteSpace is true.`n" +
    "# M <input> <ToUpperInvariant> <ToLowerInvariant>, units in hex joined by '.'.`n" +
    "# C <a> <b> <sign of string.Compare(a, b, OrdinalIgnoreCase)>.`n"
[System.IO.File]::WriteAllText($samplesPath, [CaseDump]::Samples($header), $utf8)

"source: $source"
foreach ($name in 'UPPER', 'LOWER', 'FOLD') { "${name}: $($counts[$name]) non-identity code points" }
"FOLD differs from UPPER at $($foldVsUpper.Count) code points: $diffText"
"wrote $tablePath"
"wrote $samplesPath"
