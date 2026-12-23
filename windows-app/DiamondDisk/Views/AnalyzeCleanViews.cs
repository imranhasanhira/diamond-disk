using System.Diagnostics;
using DiamondDisk.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DiamondDisk.Views;

static class WinUiHelpers
{
    public static void RevealInExplorer(string path)
    {
        try
        {
            if (File.Exists(path))
                Process.Start("explorer.exe", $"/select,\"{path}\"");
            else if (Directory.Exists(path))
                Process.Start("explorer.exe", $"\"{path}\"");
        }
        catch { }
    }

    public static string ShortDate(ulong ms)
    {
        if (ms == 0) return "—";
        try
        {
            return DateTimeOffset.FromUnixTimeMilliseconds((long)ms).ToLocalTime().ToString("MMM d, yyyy");
        }
        catch { return "—"; }
    }

    public static string YearOnly(ulong ms)
    {
        if (ms == 0) return "—";
        try
        {
            return DateTimeOffset.FromUnixTimeMilliseconds((long)ms).ToLocalTime().ToString("yyyy");
        }
        catch { return "—"; }
    }
}

public sealed class SpaceMapView : UserControl
{
    readonly AppPreferences _prefs;
    readonly Func<string?, RustScannerEngine?> _coveringEngine;
    readonly Action<string, bool> _toast;
    readonly BubblePhysicsView _bubbles = new();
    readonly TextBlock _status = new() { Opacity = 0.75 };
    readonly ComboBox _source = new() { Width = 180 };
    readonly Button _rescan = new() { Content = "Rescan" };
    readonly StackPanel _chips = new() { Orientation = Orientation.Horizontal, Spacing = 8 };
    CancellationTokenSource? _cts;

    public SpaceMapView(AppPreferences prefs, Func<string?, RustScannerEngine?> coveringEngine, Action<string, bool> toast)
    {
        _prefs = prefs;
        _coveringEngine = coveringEngine;
        _toast = toast;

        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18) };
        var title = new StackPanel();
        title.Children.Add(new TextBlock { Text = "Space Map", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        title.Children.Add(_status);
        header.Children.Add(title);
        _source.Items.Add("Home");
        foreach (var v in Volumes.List()) _source.Items.Add(v.Id);
        _source.SelectedIndex = 0;
        _source.SelectionChanged += (_, _) => _ = LoadAsync();
        header.Children.Add(_source);
        _rescan.Click += (_, _) => _ = LoadAsync();
        header.Children.Add(_rescan);
        Grid.SetRow(header, 0);
        root.Children.Add(header);

        Grid.SetRow(_bubbles, 1);
        root.Children.Add(_bubbles);

        var chipScroll = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            Padding = new Thickness(18, 8, 18, 12),
            Content = _chips
        };
        Grid.SetRow(chipScroll, 2);
        root.Children.Add(chipScroll);

        Content = root;
        Loaded += (_, _) => _ = LoadAsync();
    }

    async Task LoadAsync()
    {
        _cts?.Cancel();
        _cts = new CancellationTokenSource();
        var src = _source.SelectedItem as string;
        var rootPath = src == "Home" ? null : src;
        _rescan.IsEnabled = false;
        _status.Text = "Mapping space…";
        try
        {
            var sum = await CareClient.SpaceSummaryAsync(
                rootPath,
                _coveringEngine(rootPath),
                p => DispatcherQueue.TryEnqueue(() => _status.Text = p.Phase),
                _cts.Token);
            _status.Text = $"{sum.Children.Count} categories · {_prefs.FormatBytes(sum.Size)}";
            _bubbles.SetData(sum.Children, _prefs.FormatBytes, b =>
            {
                if (b.Kind != "other") WinUiHelpers.RevealInExplorer(b.Path);
            });
            _chips.Children.Clear();
            foreach (var c in sum.Children)
            {
                var btn = new Button { Content = $"{c.Name} · {_prefs.FormatBytes(c.Size)}" };
                btn.Click += (_, _) => { if (c.Kind != "other") WinUiHelpers.RevealInExplorer(c.Path); };
                _chips.Children.Add(btn);
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { _toast(ex.Message, true); }
        finally { _rescan.IsEnabled = true; }
    }
}

public sealed class SmartScanView : UserControl
{
    readonly AppPreferences _prefs;
    readonly Action<string> _navigate;
    readonly Action<string, bool> _toast;
    readonly TextBlock _status = new() { Opacity = 0.75, Text = "Run a combined offline check across junk, large files, duplicates, speed, and protection." };
    readonly StackPanel _cards = new() { Spacing = 10, Padding = new Thickness(18) };
    readonly Button _runBtn = new() { Content = "Run Smart Scan" };
    readonly Button _cleanSafeBtn = new() { Content = "Clean Safe Junk", Visibility = Visibility.Collapsed };
    readonly Button _cancelBtn = new() { Content = "Cancel", IsEnabled = false };
    List<string> _safeIds = [];
    CancellationTokenSource? _cts;

    public SmartScanView(AppPreferences prefs, Action<string> navigate, Action<string, bool> toast)
    {
        _prefs = prefs;
        _navigate = navigate;
        _toast = toast;

        var root = new StackPanel();
        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18) };
        var title = new StackPanel();
        title.Children.Add(new TextBlock { Text = "Smart Scan", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        title.Children.Add(_status);
        header.Children.Add(title);
        _runBtn.Click += (_, _) => _ = RunAsync();
        _cleanSafeBtn.Click += (_, _) => _ = CleanSafeAsync();
        _cancelBtn.Click += (_, _) => _cts?.Cancel();
        header.Children.Add(_runBtn);
        header.Children.Add(_cleanSafeBtn);
        header.Children.Add(_cancelBtn);
        root.Children.Add(header);
        root.Children.Add(new ScrollViewer { Content = _cards });
        Content = root;
    }

    async Task CleanSafeAsync()
    {
        if (_safeIds.Count == 0) return;
        _cleanSafeBtn.IsEnabled = false;
        try
        {
            var res = await CareClient.CleanJunkAsync(_safeIds);
            _toast($"Freed {_prefs.FormatBytes(res.Freed)} ({res.Removed} removed, {res.Failed} failed)", res.Failed > 0);
            _safeIds.Clear();
            _cleanSafeBtn.Visibility = Visibility.Collapsed;
        }
        catch (Exception ex) { _toast(ex.Message, true); }
        finally { _cleanSafeBtn.IsEnabled = true; }
    }

    async Task RunAsync()
    {
        _cts?.Cancel();
        _cts = new CancellationTokenSource();
        _runBtn.IsEnabled = false;
        _cancelBtn.IsEnabled = true;
        _cleanSafeBtn.Visibility = Visibility.Collapsed;
        _safeIds.Clear();
        _cards.Children.Clear();
        try
        {
            _status.Text = "Scanning junk categories…";
            var junk = await CareClient.ScanJunkAsync(p => DispatcherQueue.TryEnqueue(() => _status.Text = p.Phase), _cts.Token);
            var safeItems = junk.Where(j => j.Safe).ToList();
            _safeIds = safeItems.Select(j => j.Id).ToList();
            var safeBytes = safeItems.Aggregate(0UL, (a, b) => a + b.Size);
            if (safeBytes > 0)
            {
                _cleanSafeBtn.Content = $"Clean Safe Junk ({_prefs.FormatBytes(safeBytes)})";
                _cleanSafeBtn.Visibility = Visibility.Visible;
            }
            AddCard("Cleanup", $"{_prefs.FormatBytes(safeBytes)} safe to clean across {junk.Count} categories", "cleanup");

            _status.Text = "Checking large files…";
            var large = await CareClient.FindLargeFilesAsync((ulong)Math.Max(10, _prefs.LargeFileMinMb) * 1024 * 1024, 50, null, null, null, _cts.Token);
            AddCard("Large Files", $"{large.Count} files over {_prefs.LargeFileMinMb} MB", "largeFiles");

            _status.Text = "Checking duplicates…";
            var dupes = await CareClient.FindDuplicatesAsync(1_048_576, 50, null, _cts.Token);
            AddCard("Duplicates", $"{dupes.Count} duplicate groups", "duplicates");

            _status.Text = "Checking applications, startup & protection…";
            var apps = await CareClient.ListAppsAsync(null, _cts.Token);
            AddCard("Applications", $"{apps.Apps.Count} installed apps", "apps");

            var startup = CareClient.ListStartupItems();
            AddCard("Speed", $"{startup.Count(s => s.Enabled)} enabled startup items", "speed");

            var prot = CareClient.GetProtectionStatus();
            if (prot != null) AddCard("Protection", $"{prot.Provider} · Score {prot.Score}/100", "protection");

            _status.Text = "Smart Scan complete.";
        }
        catch (OperationCanceledException) { _status.Text = "Scan cancelled."; }
        catch (Exception ex) { _toast(ex.Message, true); }
        finally { _runBtn.IsEnabled = true; _cancelBtn.IsEnabled = false; }
    }

    void AddCard(string heading, string subtitle, string target)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Padding = new Thickness(12) };
        var text = new StackPanel();
        text.Children.Add(new TextBlock { Text = heading, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, FontSize = 15 });
        text.Children.Add(new TextBlock { Text = subtitle, Opacity = 0.75 });
        row.Children.Add(text);
        var open = new Button { Content = "Review" };
        open.Click += (_, _) => _navigate(target);
        row.Children.Add(open);
        _cards.Children.Add(new Border { Child = row, CornerRadius = new CornerRadius(8), Padding = new Thickness(4) });
    }
}

public sealed class CleanupView : UserControl
{
    readonly AppPreferences _prefs;
    readonly Action<string, bool> _toast;
    readonly TextBlock _status = new() { Opacity = 0.75 };
    readonly StackPanel _list = new() { Spacing = 6, Padding = new Thickness(18) };
    readonly Button _cleanBtn = new() { Content = "Clean Selected to Recycle Bin", IsEnabled = false };
    readonly HashSet<string> _selected = [];
    List<JunkCategoryDto> _cats = [];
    CancellationTokenSource? _cts;

    public CleanupView(AppPreferences prefs, Action<string, bool> toast)
    {
        _prefs = prefs;
        _toast = toast;

        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18) };
        var t = new StackPanel();
        t.Children.Add(new TextBlock { Text = "Cleanup", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        t.Children.Add(_status);
        header.Children.Add(t);
        var rescan = new Button { Content = "Rescan" };
        rescan.Click += (_, _) => _ = ScanAsync();
        header.Children.Add(rescan);
        Grid.SetRow(header, 0);
        root.Children.Add(header);

        var sv = new ScrollViewer { Content = _list };
        Grid.SetRow(sv, 1);
        root.Children.Add(sv);

        var footer = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18, 10, 18, 12) };
        _cleanBtn.Click += (_, _) => _ = CleanAsync();
        footer.Children.Add(_cleanBtn);
        Grid.SetRow(footer, 2);
        root.Children.Add(footer);

        Content = root;
        Loaded += (_, _) => _ = ScanAsync();
    }

    async Task ScanAsync()
    {
        _cts?.Cancel();
        _cts = new CancellationTokenSource();
        _status.Text = "Scanning junk categories…";
        try
        {
            _cats = await CareClient.ScanJunkAsync(p => DispatcherQueue.TryEnqueue(() => _status.Text = p.Phase), _cts.Token);
            _selected.Clear();
            foreach (var c in _cats.Where(x => x.Safe)) _selected.Add(c.Id);
            DrawList();
            var total = _cats.Aggregate(0UL, (a, b) => a + b.Size);
            _status.Text = $"{_cats.Count} categories · {_prefs.FormatBytes(total)} found";
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { _toast(ex.Message, true); }
    }

    void DrawList()
    {
        _list.Children.Clear();
        foreach (var c in _cats)
        {
            var cb = new CheckBox
            {
                IsChecked = _selected.Contains(c.Id),
                Content = $"{c.Name} ({(c.Safe ? "Safe" : "Review")}) — {_prefs.FormatBytes(c.Size)} · {c.Count} items"
            };
            var id = c.Id;
            cb.Checked += (_, _) => { _selected.Add(id); _cleanBtn.IsEnabled = _selected.Count > 0; };
            cb.Unchecked += (_, _) => { _selected.Remove(id); _cleanBtn.IsEnabled = _selected.Count > 0; };
            _list.Children.Add(cb);
            if (!string.IsNullOrEmpty(c.Description))
                _list.Children.Add(new TextBlock { Text = c.Description, Opacity = 0.65, FontSize = 11, Margin = new Thickness(28, 0, 0, 4) });
        }
        _cleanBtn.IsEnabled = _selected.Count > 0;
    }

    async Task CleanAsync()
    {
        if (_selected.Count == 0) return;
        _cleanBtn.IsEnabled = false;
        try
        {
            var res = await CareClient.CleanJunkAsync(_selected.ToList());
            _toast($"Freed {_prefs.FormatBytes(res.Freed)} ({res.Removed} removed, {res.Failed} failed)", res.Failed > 0);
            await ScanAsync();
        }
        catch (Exception ex) { _toast(ex.Message, true); }
    }
}

public sealed class LargeFilesView : UserControl
{
    readonly AppPreferences _prefs;
    readonly Func<RustScannerEngine?> _coveringEngine;
    readonly Action<string, bool> _toast;
    readonly TextBlock _banner = new() { Opacity = 0.85 };
    readonly StackPanel _list = new() { Spacing = 4, Padding = new Thickness(18) };
    readonly ComboBox _threshold = new() { Width = 110 };
    readonly TextBox _customMb = new() { Width = 72, PlaceholderText = "MB" };
    readonly ComboBox _typeFilter = new() { Width = 120 };
    readonly ComboBox _sort = new() { Width = 105 };
    readonly Button _cancelBtn = new() { Content = "Cancel", IsEnabled = false };
    readonly Button _trashBtn = new() { Content = "Move Selected to Recycle Bin", IsEnabled = false };
    readonly HashSet<string> _selected = [];
    List<LargeFileDto> _files = [];
    CancellationTokenSource? _cts;

    public LargeFilesView(AppPreferences prefs, Func<RustScannerEngine?> coveringEngine, Action<string, bool> toast)
    {
        _prefs = prefs;
        _coveringEngine = coveringEngine;
        _toast = toast;

        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Padding = new Thickness(18) };
        header.Children.Add(new TextBlock { Text = "Large Files", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        foreach (var preset in new[] { "50 MB", "100 MB", "250 MB", "500 MB", "1 GB", "2 GB" }) _threshold.Items.Add(preset);
        _threshold.SelectedIndex = 3;
        _threshold.SelectionChanged += (_, _) =>
        {
            var mb = _threshold.SelectedIndex switch { 0 => 50, 1 => 100, 2 => 250, 3 => 500, 4 => 1024, _ => 2048 };
            _prefs.LargeFileMinMb = mb;
            _customMb.Text = mb.ToString();
            _prefs.Save();
            _ = ScanAsync();
        };
        header.Children.Add(_threshold);
        _customMb.Text = _prefs.LargeFileMinMb.ToString();
        header.Children.Add(_customMb);
        var applyMb = new Button { Content = "Apply" };
        applyMb.Click += (_, _) =>
        {
            if (int.TryParse(_customMb.Text.Trim(), out var mb))
            {
                _prefs.LargeFileMinMb = Math.Clamp(mb, 10, 100_000);
                _customMb.Text = _prefs.LargeFileMinMb.ToString();
                _prefs.Save();
                _ = ScanAsync();
            }
        };
        header.Children.Add(applyMb);
        foreach (var kind in new[] { "All", "Videos", "Archives", "Disk images", "Installers", "Other" }) _typeFilter.Items.Add(kind);
        _typeFilter.SelectedIndex = 0;
        _typeFilter.SelectionChanged += (_, _) => DrawRows();
        header.Children.Add(_typeFilter);
        _sort.Items.Add("Largest");
        _sort.Items.Add("Oldest");
        _sort.SelectedIndex = 0;
        _sort.SelectionChanged += (_, _) => DrawRows();
        header.Children.Add(_sort);
        var rescan = new Button { Content = "Rescan" };
        rescan.Click += (_, _) => _ = ScanAsync();
        header.Children.Add(rescan);
        _cancelBtn.Click += (_, _) => _cts?.Cancel();
        header.Children.Add(_cancelBtn);
        Grid.SetRow(header, 0);
        root.Children.Add(header);

        var bannerHost = new Border { Padding = new Thickness(18, 6, 18, 6), Child = _banner };
        Grid.SetRow(bannerHost, 1);
        root.Children.Add(bannerHost);

        var sv = new ScrollViewer { Content = _list };
        Grid.SetRow(sv, 2);
        root.Children.Add(sv);

        var footer = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18, 10, 18, 12) };
        _trashBtn.Click += (_, _) => TrashSelected();
        footer.Children.Add(_trashBtn);
        Grid.SetRow(footer, 3);
        root.Children.Add(footer);

        Content = root;
        Loaded += (_, _) => _ = ScanAsync();
    }

    async Task ScanAsync()
    {
        _cts?.Cancel();
        _cts = new CancellationTokenSource();
        _cancelBtn.IsEnabled = true;
        _files = [];
        _selected.Clear();
        _banner.Text = "Scanning for large files…";
        try
        {
            var minBytes = (ulong)Math.Max(10, _prefs.LargeFileMinMb) * 1024 * 1024;
            _files = await CareClient.FindLargeFilesAsync(
                minBytes,
                300,
                _coveringEngine(),
                p => DispatcherQueue.TryEnqueue(() => _banner.Text = $"{p.Phase} · {p.Done:N0} files checked · {_files.Count} found"),
                partial => DispatcherQueue.TryEnqueue(() => { _files = partial; DrawRows(); }),
                _cts.Token);
            DrawRows();
            _banner.Text = $"{_files.Count} files ≥ {_prefs.LargeFileMinMb} MB";
        }
        catch (OperationCanceledException) { _banner.Text = "Scan cancelled."; }
        catch (Exception ex) { _toast(ex.Message, true); }
        finally { _cancelBtn.IsEnabled = false; }
    }

    void DrawRows()
    {
        _list.Children.Clear();
        var filterKey = _typeFilter.SelectedIndex switch
        {
            1 => "video",
            2 => "archive",
            3 => "disk-image",
            4 => "installer",
            5 => "other",
            _ => "all"
        };
        var filtered = _files.Where(f =>
            filterKey == "all" ||
            (filterKey == "other"
                ? f.Kind is not ("video" or "archive" or "disk-image" or "installer")
                : string.Equals(f.Kind, filterKey, StringComparison.OrdinalIgnoreCase)));
        var sorted = _sort.SelectedIndex == 1
            ? filtered.OrderBy(f => f.Modified).ToList()
            : filtered.OrderByDescending(f => f.Size).ToList();
        foreach (var f in sorted)
        {
            var row = new Grid();
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(100) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(34) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(92) });

            var cb = new CheckBox { IsChecked = _selected.Contains(f.Path) };
            var p = f.Path;
            cb.Checked += (_, _) => { _selected.Add(p); _trashBtn.IsEnabled = _selected.Count > 0; };
            cb.Unchecked += (_, _) => { _selected.Remove(p); _trashBtn.IsEnabled = _selected.Count > 0; };
            Grid.SetColumn(cb, 0);
            row.Children.Add(cb);

            var info = new StackPanel();
            info.Children.Add(new TextBlock { Text = f.Name, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            info.Children.Add(new TextBlock { Text = f.Path, FontSize = 11, Opacity = 0.65 });
            Grid.SetColumn(info, 1);
            row.Children.Add(info);

            var mod = new TextBlock { Text = WinUiHelpers.ShortDate(f.Modified), Opacity = 0.7, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(mod, 2);
            row.Children.Add(mod);

            var rev = new Button { Content = "Open", FontSize = 11 };
            rev.Click += (_, _) => WinUiHelpers.RevealInExplorer(p);
            Grid.SetColumn(rev, 3);
            row.Children.Add(rev);

            var sz = new TextBlock { Text = _prefs.FormatBytes(f.Size), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(sz, 4);
            row.Children.Add(sz);

            _list.Children.Add(row);
        }
        _trashBtn.IsEnabled = _selected.Count > 0;
    }

    void TrashSelected()
    {
        var ok = 0;
        var kept = new List<LargeFileDto>();
        foreach (var f in _files)
        {
            if (_selected.Contains(f.Path) && TrashQueue.MoveToRecycleBin(f.Path))
                ok++;
            else
                kept.Add(f);
        }
        _files = kept;
        _selected.Clear();
        DrawRows();
        _toast($"Moved {ok} file(s) to Recycle Bin", false);
    }
}

public sealed class DuplicatesView : UserControl
{
    readonly AppPreferences _prefs;
    readonly Action<string, bool> _toast;
    readonly TextBlock _status = new() { Opacity = 0.75 };
    readonly StackPanel _list = new() { Spacing = 8, Padding = new Thickness(18) };
    readonly Button _trashBtn = new() { Content = "Move Selected to Recycle Bin", IsEnabled = false };
    readonly HashSet<string> _selected = [];
    List<DuplicateGroupDto> _groups = [];
    CancellationTokenSource? _cts;

    public DuplicatesView(AppPreferences prefs, Action<string, bool> toast)
    {
        _prefs = prefs;
        _toast = toast;

        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18) };
        var t = new StackPanel();
        t.Children.Add(new TextBlock { Text = "Duplicates", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        t.Children.Add(_status);
        header.Children.Add(t);
        var scan = new Button { Content = "Rescan" };
        scan.Click += (_, _) => _ = ScanAsync();
        header.Children.Add(scan);
        var keepNewest = new Button { Content = "Keep Newest" };
        keepNewest.Click += (_, _) => AutoSelect(newest: true);
        header.Children.Add(keepNewest);
        var keepOldest = new Button { Content = "Keep Oldest" };
        keepOldest.Click += (_, _) => AutoSelect(newest: false);
        header.Children.Add(keepOldest);
        Grid.SetRow(header, 0);
        root.Children.Add(header);

        var sv = new ScrollViewer { Content = _list };
        Grid.SetRow(sv, 1);
        root.Children.Add(sv);

        var footer = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18, 10, 18, 12) };
        _trashBtn.Click += (_, _) => TrashSelected();
        footer.Children.Add(_trashBtn);
        Grid.SetRow(footer, 2);
        root.Children.Add(footer);

        Content = root;
        Loaded += (_, _) => _ = ScanAsync();
    }

    async Task ScanAsync()
    {
        _cts?.Cancel();
        _cts = new CancellationTokenSource();
        _status.Text = "Scanning for exact duplicates…";
        try
        {
            _groups = await CareClient.FindDuplicatesAsync(1_048_576, 200, p => DispatcherQueue.TryEnqueue(() => _status.Text = p.Phase), _cts.Token);
            _selected.Clear();
            Draw();
            var wasted = _groups.Aggregate(0UL, (a, g) => a + g.WastedBytes);
            _status.Text = $"{_groups.Count} duplicate groups · {_prefs.FormatBytes(wasted)} wasted";
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { _toast(ex.Message, true); }
    }

    void AutoSelect(bool newest)
    {
        _selected.Clear();
        foreach (var g in _groups)
        {
            var ordered = newest ? g.Files.OrderByDescending(f => f.Modified).ToList() : g.Files.OrderBy(f => f.Modified).ToList();
            for (var i = 1; i < ordered.Count; i++) _selected.Add(ordered[i].Path);
        }
        Draw();
    }

    void Draw()
    {
        _list.Children.Clear();
        foreach (var g in _groups)
        {
            _list.Children.Add(new TextBlock { Text = $"{g.Files.Count} copies · {_prefs.FormatBytes(g.Size)} each ({_prefs.FormatBytes(g.WastedBytes)} wasted)", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            foreach (var f in g.Files)
            {
                var drow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                var cb = new CheckBox { IsChecked = _selected.Contains(f.Path), Content = $"{f.Path} ({WinUiHelpers.ShortDate(f.Modified)})" };
                var p = f.Path;
                cb.Checked += (_, _) => { _selected.Add(p); _trashBtn.IsEnabled = _selected.Count > 0; };
                cb.Unchecked += (_, _) => { _selected.Remove(p); _trashBtn.IsEnabled = _selected.Count > 0; };
                var rev = new Button { Content = "Open", FontSize = 11 };
                rev.Click += (_, _) => WinUiHelpers.RevealInExplorer(p);
                drow.Children.Add(cb);
                drow.Children.Add(rev);
                _list.Children.Add(drow);
            }
        }
        _trashBtn.IsEnabled = _selected.Count > 0;
    }

    void TrashSelected()
    {
        var ok = 0;
        foreach (var p in _selected.ToList())
            if (TrashQueue.MoveToRecycleBin(p)) ok++;
        _selected.Clear();
        _toast($"Moved {ok} duplicate(s) to Recycle Bin", false);
        _ = ScanAsync();
    }
}

public sealed class AdvisorView : UserControl
{
    readonly Action<string>? _navigate;
    readonly TextBox _input = new() { PlaceholderText = "Ask what is safe to clean or what uses space…", Width = 360 };
    readonly TextBlock _answer = new() { TextWrapping = TextWrapping.Wrap, Opacity = 0.85 };
    readonly StackPanel _suggestions = new() { Spacing = 8 };

    public AdvisorView(Action<string>? navigate = null)
    {
        _navigate = navigate;
        var root = new StackPanel { Padding = new Thickness(18), Spacing = 12 };
        root.Children.Add(new TextBlock { Text = "Advisor", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        root.Children.Add(new TextBlock { Text = "100% offline local guidance based on your latest scans.", Opacity = 0.7 });
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        row.Children.Add(_input);
        var ask = new Button { Content = "Ask" };
        ask.Click += (_, _) => RunAdvice();
        row.Children.Add(ask);
        root.Children.Add(row);
        root.Children.Add(_answer);
        root.Children.Add(new ScrollViewer { Content = _suggestions });
        Content = root;
        RunAdvice();
    }

    void RunAdvice()
    {
        var adv = CareClient.GetLocalAdvice(_input.Text);
        _answer.Text = adv.Answer;
        _suggestions.Children.Clear();
        foreach (var s in adv.Suggestions)
        {
            var card = new StackPanel { Spacing = 2, Padding = new Thickness(10) };
            card.Children.Add(new TextBlock { Text = $"{s.Verdict.ToUpperInvariant()} — {s.Path}", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            card.Children.Add(new TextBlock { Text = s.Reason, Opacity = 0.75 });
            card.Children.Add(new TextBlock { Text = s.ActionHint, FontSize = 11, Opacity = 0.65 });
            if (_navigate != null)
            {
                var hint = $"{s.Path} {s.Reason}".ToLowerInvariant();
                var (lbl, target) = hint.Contains("duplicate")
                    ? ("Open Duplicates", "duplicates")
                    : hint.Contains("large")
                        ? ("Open Large Files", "largeFiles")
                        : hint.Contains("app") || hint.Contains(".exe")
                            ? ("Open Applications", "apps")
                            : ("Open Cleanup", "cleanup");
                var open = new Button { Content = lbl, FontSize = 11 };
                open.Click += (_, _) => _navigate(target);
                card.Children.Add(open);
            }
            _suggestions.Children.Add(card);
        }
    }
}
