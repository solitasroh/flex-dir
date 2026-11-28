// Drives the C# app's own stores to produce the Rust persist fixtures and expectations.
//
//   dotnet run -- golden <dir>                 files the C# stores write, plus json tables
//   dotnet run -- read <kind> <cases> <out>    how the C# stores read each file in <cases>
//   dotnet run -- probe                        one-off answers printed to stdout
//
// <kind> is settings | favorites | view-state | usage. Dump lines are tab separated and use
// the same text form the Rust tests render, so a diff is a behaviour difference.
//
// From tools/persist-probe: `dotnet build`, then from the repository root (its global.json
// pins the 9 SDK, the built exe needs no SDK):
//   P=tools/persist-probe/bin/Debug/net10.0/PersistProbe.exe
//   F=crates/flexdir-core/tests/fixtures/persist
//   $P golden $F/golden
//   $P read settings $F/settings/cases $F/settings/expected.tsv   (same for the other kinds)
//   $P read settings $F/settings/rust-written $F/settings/rust-written.tsv   (files Rust wrote)
using System.Globalization;
using System.Text;
using System.Text.Json;

using FlexDir.Core.Favorites;
using FlexDir.Core.Locations;
using FlexDir.Core.Settings;
using FlexDir.Core.Sorting;
using FlexDir.Core.Tools;
using FlexDir.Core.ViewState;
using FlexDir.Shell.Favorites;
using FlexDir.Shell.Settings;
using FlexDir.Shell.Usage;
using FlexDir.Shell.ViewState;

using SortKey = FlexDir.Core.Sorting.SortKey;

return args switch
{
    ["golden", var dir] => await Golden(dir),
    ["read", var kind, var cases, var output] => await Read(kind, cases, output),
    ["probe"] => await Probe(),
    _ => Usage(),
};

static int Usage()
{
    Console.Error.WriteLine("usage: golden <dir> | read <kind> <cases> <out> | probe");
    return 2;
}

static string Esc(string? s)
{
    if (s is null)
    {
        return "null";
    }

    var b = new StringBuilder("\"");
    foreach (var c in s)
    {
        if (c >= 0x20 && c < 0x7F && c != '"' && c != '\\')
        {
            b.Append(c);
        }
        else
        {
            b.Append("\\u").Append(((int)c).ToString("X4", CultureInfo.InvariantCulture));
        }
    }

    return b.Append('"').ToString();
}

static string D(double d) => d.ToString("R", CultureInfo.InvariantCulture);

static string B(bool b) => b ? "true" : "false";

static LocationId L(string path)
    => LocationId.TryParse(path, out var l, out var e) ? l : throw new ArgumentException($"{path}: {e}");

static string TempDir()
{
    var dir = Path.Combine(Path.GetTempPath(), "persist-probe-" + Guid.NewGuid().ToString("N"));
    Directory.CreateDirectory(dir);
    return dir;
}

static string DumpSettings(AppSettings s)
    => $"startMode={s.StartMode} startFolder={Esc(s.StartFolder?.DisplayPath)} hidden={B(s.ShowHiddenItems)} "
     + $"theme={s.Theme} preset={s.TerminalPreset} exe={Esc(s.TerminalExecutable)} args={Esc(s.TerminalArguments)}";

static string DumpFavorites(IReadOnlyList<Favorite> f)
    => $"count={f.Count} items=[{string.Join(",", f.Select(x => $"{Esc(x.Path.DisplayPath)}|{Esc(x.Label)}"))}]";

static string DumpFolder(FolderViewState? f)
    => f is null
        ? "null"
        : $"mode={f.Mode} sort={string.Join(",", f.Sort.Select(o => $"{o.Key}:{(o.Descending ? "desc" : "asc")}"))} "
        + $"group={f.GroupBy?.ToString() ?? "null"} collapsed=[{string.Join(",", f.Collapsed.Select(Esc))}]";

static string DumpGlobal(GlobalViewState g)
{
    var window = g.Window is { } w ? $"{D(w.X)},{D(w.Y)},{D(w.Width)},{D(w.Height)},{B(w.Maximized)}" : "none";
    var panes = g.Panes is null
        ? "none"
        : "[" + string.Join(";", g.Panes.Select(p =>
            $"tabs={string.Join(",", p.Tabs.Tabs.Select(t => $"{Esc(t.Folder.DisplayPath)}/{B(t.IsPinned)}/{Esc(t.Title)}"))} "
          + $"active={p.Tabs.ActiveIndex} cols={D(p.Columns.Name)},{D(p.Columns.Size)},{D(p.Columns.Type)},{D(p.Columns.Modified)}")) + "]";
    return $"ratio={D(g.SplitterRatio)} window={window} panes={panes} count={g.PaneCount} row={D(g.RowRatio)} "
         + $"tree={B(g.TreeVisible)} width={D(g.TreeWidth)}";
}

static string Thrown(Exception e) => $"THROW {e.GetType().Name}";

static async Task<int> Read(string kind, string cases, string output)
{
    var lines = new List<string>();
    foreach (var file in Directory.GetFiles(cases).OrderBy(f => Path.GetFileName(f), StringComparer.Ordinal))
    {
        var name = Path.GetFileName(file);
        var dir = TempDir();
        switch (kind)
        {
            case "settings":
            {
                File.Copy(file, Path.Combine(dir, JsonSettingsStore.FileName));
                string dump;
                try { dump = DumpSettings(await new JsonSettingsStore(dir).LoadAsync(default)); }
                catch (Exception e) { dump = Thrown(e); }
                var bak = File.Exists(Path.Combine(dir, JsonSettingsStore.FileName + ".bak"));
                lines.Add($"{name}\t{dump} bak={B(bak)}");
                break;
            }
            case "favorites":
            {
                File.Copy(file, Path.Combine(dir, JsonFavoriteStore.FileName));
                string dump;
                try { dump = DumpFavorites(await new JsonFavoriteStore(dir).LoadAsync(default)); }
                catch (Exception e) { dump = Thrown(e); }
                var bak = File.Exists(Path.Combine(dir, JsonFavoriteStore.FileName + ".bak"));
                lines.Add($"{name}\t{dump} bak={B(bak)}");
                break;
            }
            case "view-state":
            {
                var path = Path.Combine(dir, JsonViewStateStore.FileName);
                File.Copy(file, path);
                var store = new JsonViewStateStore(dir);
                string global;
                try { global = DumpGlobal(await store.LoadGlobalAsync(default)); }
                catch (Exception e) { global = Thrown(e); }
                lines.Add($"{name}\tglobal\t{global}");
                foreach (var key in FolderKeys(File.ReadAllText(path)))
                {
                    string folder;
                    if (!LocationId.TryParse(key, out var at, out _))
                    {
                        folder = "unparsable";
                    }
                    else
                    {
                        try { folder = DumpFolder(await store.TryLoadAsync(at, default)); }
                        catch (Exception e) { folder = Thrown(e); }
                    }

                    lines.Add($"{name}\tfolder\t{Esc(key)}\t{folder}");
                }

                break;
            }
            case "usage":
            {
                var path = Path.Combine(dir, FileUsageLog.FileName);
                File.Copy(file, path);
                var before = new FileInfo(path).Length;
                var at = new DateTimeOffset(2026, 8, 5, 9, 0, 0, TimeSpan.FromHours(9));
                await new FileUsageLog(dir).RecordAsync(at, default);
                lines.Add($"{name}\tappended={B(new FileInfo(path).Length != before)}");
                break;
            }
            default:
                return Usage();
        }

        Directory.Delete(dir, recursive: true);
    }

    await File.WriteAllTextAsync(output, string.Join("\n", lines) + "\n", new UTF8Encoding(false));
    return 0;
}

// Folder keys present in the file, for asking the store about each. A file JsonDocument cannot
// read has none to ask about.
static IEnumerable<string> FolderKeys(string text)
{
    var keys = new List<string>();
    try
    {
        using var doc = JsonDocument.Parse(text);
        if (doc.RootElement.ValueKind == JsonValueKind.Object
            && doc.RootElement.TryGetProperty("folders", out var folders)
            && folders.ValueKind == JsonValueKind.Object)
        {
            foreach (var p in folders.EnumerateObject())
            {
                if (!keys.Contains(p.Name, StringComparer.Ordinal))
                {
                    keys.Add(p.Name);
                }
            }
        }
    }
    catch (Exception)
    {
    }

    return keys;
}

static async Task<string> SaveSettings(string outDir, string name, AppSettings s)
{
    var dir = TempDir();
    try
    {
        await new JsonSettingsStore(dir).SaveAsync(s, default);
        File.Copy(Path.Combine(dir, JsonSettingsStore.FileName), Path.Combine(outDir, name + ".json"), overwrite: true);
        return $"{name}\t{DumpSettings(s)}";
    }
    catch (Exception e)
    {
        return $"{name}\t{Thrown(e)}";
    }
    finally
    {
        Directory.Delete(dir, recursive: true);
    }
}

static async Task<string> SaveFavorites(string outDir, string name, IReadOnlyList<Favorite> f)
{
    var dir = TempDir();
    try
    {
        await new JsonFavoriteStore(dir).SaveAsync(f, default);
        File.Copy(Path.Combine(dir, JsonFavoriteStore.FileName), Path.Combine(outDir, name + ".json"), overwrite: true);
        return $"{name}\t{DumpFavorites(f)}";
    }
    catch (Exception e)
    {
        return $"{name}\t{Thrown(e)}";
    }
    finally
    {
        Directory.Delete(dir, recursive: true);
    }
}

static async Task<string> SaveViewState(
    string outDir, string name, GlobalViewState? global, params (string Folder, FolderViewState State)[] folders)
{
    var dir = TempDir();
    try
    {
        var store = new JsonViewStateStore(dir);
        foreach (var (folder, state) in folders)
        {
            await store.SaveAsync(L(folder), state, default);
        }

        if (global is not null)
        {
            await store.SaveGlobalAsync(global, default);
        }

        File.Copy(Path.Combine(dir, JsonViewStateStore.FileName), Path.Combine(outDir, name + ".json"), overwrite: true);
        return $"{name}\tok";
    }
    catch (Exception e)
    {
        return $"{name}\t{Thrown(e)}";
    }
    finally
    {
        Directory.Delete(dir, recursive: true);
    }
}

static PaneState Pane(int active, PaneColumns? columns, params TabState[] tabs)
    => new(new PaneTabsState(tabs, active), columns ?? PaneColumns.Default);

static TabState Tab(string folder, bool pinned = false, string? title = null) => new(L(folder), pinned, title);

static FolderViewState Folder(ViewMode mode, SortKey? group, string[]? collapsed, params SortOrder[] sort)
    => new(mode, sort, group, collapsed);

static async Task<int> Golden(string root)
{
    var log = new List<string>();

    var settings = Directory.CreateDirectory(Path.Combine(root, "settings")).FullName;
    log.Add(await SaveSettings(settings, "default", AppSettings.Default));
    log.Add(await SaveSettings(settings, "custom", new AppSettings
    {
        StartMode = StartFolderMode.Fixed,
        StartFolder = L(@"C:\work"),
        ShowHiddenItems = true,
        Theme = ThemeMode.Dark,
        TerminalPreset = TerminalPreset.Custom,
        TerminalExecutable = "wezterm-gui.exe",
        TerminalArguments = "start --cwd \"{path}\"",
    }));
    foreach (var preset in Enum.GetValues<TerminalPreset>())
    {
        log.Add(await SaveSettings(settings, "preset-" + preset, AppSettings.Default with { TerminalPreset = preset }));
    }

    log.Add(await SaveSettings(settings, "fixed-unc", AppSettings.Default with
    {
        StartMode = StartFolderMode.Fixed,
        StartFolder = L(@"\\10.10.10.23\home\sub"),
        Theme = ThemeMode.Light,
    }));
    log.Add(await SaveSettings(settings, "blank-custom", AppSettings.Default with
    {
        TerminalPreset = TerminalPreset.Custom,
        TerminalExecutable = "   ",
        TerminalArguments = "",
    }));
    log.Add(await SaveSettings(settings, "unicode", AppSettings.Default with
    {
        StartMode = StartFolderMode.Fixed,
        StartFolder = L(@"D:\사진\2026 여름"),
        TerminalPreset = TerminalPreset.Custom,
        TerminalExecutable = @"C:\도구\터미널.exe",
        TerminalArguments = "--title '작업' <&>+`\t {path} \U0001F600 é",
    }));

    var favorites = Directory.CreateDirectory(Path.Combine(root, "favorites")).FullName;
    log.Add(await SaveFavorites(favorites, "example", [new(L(@"C:\work"), "작업"), new(L(@"\\10.10.10.23\home"), "NAS")]));
    log.Add(await SaveFavorites(favorites, "empty", []));
    log.Add(await SaveFavorites(favorites, "special", [
        new(L(@"C:\a b\c"), "\"q\" 'x' <y> &z +w \\ /"),
        new(L(@"D:\"), @"D:\"),
        new(L(@"\\srv"), "서버 \U0001F600"),
    ]));

    var views = Directory.CreateDirectory(Path.Combine(root, "view-state")).FullName;
    log.Add(await SaveViewState(views, "example",
        new GlobalViewState(0.5, new WindowPlacement(100, 80, 1280, 800, false),
            [
                Pane(1, new PaneColumns(400, 70, 200, 180), Tab(@"C:\work", true, "일감"), Tab(@"D:\")),
                Pane(0, null, Tab(@"\\10.10.10.23\home")),
            ],
            PaneCount: 2),
        (@"C:\work", Folder(ViewMode.Details, SortKey.Type, ["PNG"], new SortOrder(SortKey.Name)))));
    log.Add(await SaveViewState(views, "default-global", GlobalViewState.Default));
    log.Add(await SaveViewState(views, "folders", null,
        (@"C:\Temp\Docs", Folder(ViewMode.Tiles, null, null, new SortOrder(SortKey.Size, true))),
        (@"C:\Temp\Photos", Folder(ViewMode.LargeIcons, SortKey.Modified, ["오늘", "어제", "오늘"],
            new SortOrder(SortKey.Modified, true), new SortOrder(SortKey.Name))),
        (@"\\server\share\dir", Folder(ViewMode.List, SortKey.Name, ["ㄱ", "A", "\U0001F600"], new SortOrder(SortKey.Type))),
        (@"C:\사진\여름", Folder(ViewMode.Details, null, [], new SortOrder(SortKey.Name, true))),
        (@"c:\temp\docs", Folder(ViewMode.List, null, null, new SortOrder(SortKey.Name)))));
    log.Add(await SaveViewState(views, "fractions",
        new GlobalViewState(0.123456789, new WindowPlacement(-8.5, 133.33333333333334, 1e3, 0.1 + 0.2, true),
            [
                Pane(2, new PaneColumns(48.5, 800, 120, 140),
                    Tab(@"C:\a", false, "t \"<>&'+\\ é \U0001F600"), Tab(@"C:\b", true), Tab(@"\\srv\share")),
                Pane(0, new PaneColumns(320, 90, 120, 141), Tab(@"E:\")),
                Pane(0, null, Tab(@"C:\c")),
                Pane(0, null, Tab(@"C:\d")),
            ],
            PaneCount: 4, RowRatio: 0.7, TreeVisible: false, TreeWidth: 300.25)));
    log.Add(await SaveViewState(views, "folded",
        new GlobalViewState(0.25, null, [Pane(0, null, Tab(@"C:\Shown")), Pane(0, null, Tab(@"C:\Folded"))], PaneCount: 1)));
    log.Add(await SaveViewState(views, "both",
        new GlobalViewState(0.6, new WindowPlacement(0, 0, 800, 600, false), [Pane(0, null, Tab(@"C:\x"))]),
        (@"C:\m1", Folder(ViewMode.Details, null, null, new SortOrder(SortKey.Name))),
        (@"C:\m2", Folder(ViewMode.List, SortKey.Size, null, new SortOrder(SortKey.Type))),
        (@"C:\m3", Folder(ViewMode.Tiles, SortKey.Type, ["", "TXT"], new SortOrder(SortKey.Size))),
        (@"C:\m4", Folder(ViewMode.LargeIcons, null, null, new SortOrder(SortKey.Modified, true), new SortOrder(SortKey.Size)))));

    var usage = Directory.CreateDirectory(Path.Combine(root, "usage")).FullName;
    {
        var dir = TempDir();
        var log5 = new FileUsageLog(dir);
        await log5.RecordAsync(new DateTimeOffset(2026, 8, 5, 9, 0, 0, TimeSpan.FromHours(9)), default);
        await log5.RecordAsync(new DateTimeOffset(2026, 8, 5, 21, 0, 0, TimeSpan.FromHours(9)), default);
        await log5.RecordAsync(new DateTimeOffset(2026, 8, 6, 0, 30, 5, TimeSpan.FromMinutes(-330)), default);
        await log5.RecordAsync(new DateTimeOffset(2026, 8, 7, 23, 59, 59, TimeSpan.Zero), default);
        File.Copy(Path.Combine(dir, FileUsageLog.FileName), Path.Combine(usage, "written.log"), overwrite: true);
        Directory.Delete(dir, recursive: true);
    }

    var json = Directory.CreateDirectory(Path.Combine(root, "json")).FullName;
    await File.WriteAllTextAsync(Path.Combine(json, "escapes.txt"), Escapes(), new UTF8Encoding(false));
    await File.WriteAllTextAsync(Path.Combine(json, "doubles.txt"), Doubles(), new UTF8Encoding(false));

    await File.WriteAllTextAsync(Path.Combine(root, "golden.log"), string.Join("\n", log) + "\n", new UTF8Encoding(false));
    return 0;
}

// How System.Text.Json writes each UTF-16 unit inside a string, as ranges of the same kind:
// `lit` (the unit itself), `u` (\uXXXX of the unit), or `x <text>` / `throw <type>` singles.
static string Escapes()
{
    static string Kind(int c)
    {
        string token;
        try
        {
            var s = JsonSerializer.Serialize(((char)c).ToString());
            token = s[1..^1];
        }
        catch (Exception e)
        {
            return "throw " + e.GetType().Name;
        }

        if (token == ((char)c).ToString())
        {
            return "lit";
        }

        return token == "\\u" + c.ToString("X4", CultureInfo.InvariantCulture) ? "u" : "x " + token;
    }

    var b = new StringBuilder();
    var start = 0;
    var kind = Kind(0);
    for (var c = 1; c <= 0x10000; c++)
    {
        var next = c <= 0xFFFF ? Kind(c) : null;
        if (next != kind)
        {
            b.Append(CultureInfo.InvariantCulture, $"{start:X4}-{c - 1:X4} {kind}\n");
            start = c;
            kind = next!;
        }
    }

    b.Append("pair ").Append(JsonSerializer.Serialize("\U0001F600")[1..^1]).Append('\n');
    return b.ToString();
}

static string Doubles()
{
    var values = new List<double>
    {
        0, -0.0, 0.5, 0.1 + 0.2, 1.0 / 3, 2.0 / 3, 220, 1280, -8, -8.5, 133.33333333333334, 0.123456789,
        1e14, 1e15, 1e16, 123456789012345678, 1e21, 1e22, 1e-4, 1e-5, 0.0001234, 0.00001234, 5e-324,
        double.MaxValue, double.Epsilon, 12345.678, 100, 99.99, 1.5e-7, 0.7, 300.25, 48.5, 4.35, 1e300,
        9007199254740993, 0.3, 2.5e-5, 123456789012345.6, 1234567890123456.7,
    };
    var random = new Random(42);
    for (var i = 0; i < 400; i++)
    {
        var exponent = random.Next(-30, 30);
        var v = random.NextDouble() * Math.Pow(10, exponent);
        values.Add(random.Next(2) == 0 ? v : -v);
    }

    for (var i = 0; i < 200; i++)
    {
        var bits = random.NextInt64();
        var v = BitConverter.Int64BitsToDouble(bits);
        if (double.IsFinite(v))
        {
            values.Add(v);
        }
    }

    var b = new StringBuilder();
    foreach (var v in values)
    {
        var bits = BitConverter.DoubleToInt64Bits(v).ToString("X16", CultureInfo.InvariantCulture);
        b.Append(CultureInfo.InvariantCulture, $"{bits}\t{JsonSerializer.Serialize(v)}\t{D(v)}\n");
    }

    return b.ToString();
}

static async Task<int> Probe()
{
    void Say(string what, Func<string> f)
    {
        string r;
        try { r = f(); }
        catch (Exception e) { r = $"{Thrown(e)}: {e.Message}"; }
        Console.WriteLine($"{what}\t{r}");
    }

    Say("serialize lone D800", () => JsonSerializer.Serialize("a\uD800b"));
    Say("serialize lone DC00", () => JsonSerializer.Serialize("a\uDC00b"));
    Say("deserialize lone D800", () => Esc(JsonSerializer.Deserialize<string>("\"a\\uD800b\"")));
    Say("deserialize lone DC00", () => Esc(JsonSerializer.Deserialize<string>("\"a\\uDC00b\"")));
    Say("deserialize pair", () => Esc(JsonSerializer.Deserialize<string>("\"\\uD83D\\uDE00\"")));
    Say("deserialize raw lone in text", () => Esc(JsonSerializer.Deserialize<string>("\"a\uD800b\"")));

    var dir = TempDir();
    try
    {
        await new JsonViewStateStore(dir).SaveGlobalAsync(
            new GlobalViewState(0.5, null, [Pane(0, null, Tab(@"C:\a\x" + "\uD800" + "y", false, "t\uD800"))]), default);
        Console.WriteLine("save lone in view-state\t" + File.ReadAllText(Path.Combine(dir, JsonViewStateStore.FileName)).ReplaceLineEndings("\\n"));
    }
    catch (Exception e)
    {
        Console.WriteLine($"save lone in view-state\t{Thrown(e)}: {e.Message}");
    }
    finally
    {
        Directory.Delete(dir, recursive: true);
    }

    Say("serialize sample", () => JsonSerializer.Serialize(new { a = 1, b = (string?)null, c = new[] { 1, 2 } },
        new JsonSerializerOptions { WriteIndented = true }).ReplaceLineEndings("\\n") + " newline=" + Esc(Environment.NewLine));
    Say("indent empty array", () => JsonSerializer.Serialize(new { a = Array.Empty<int>(), o = new { } },
        new JsonSerializerOptions { WriteIndented = true }).Replace("\r", "\\r").Replace("\n", "\\n"));
    return 0;
}
