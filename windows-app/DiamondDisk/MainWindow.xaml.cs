using System.Text;
using DiamondDisk.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using WinRT.Interop;

namespace DiamondDisk;

public sealed partial class MainWindow : Window
{
    readonly AppPreferences _prefs = AppPreferences.Load();
    readonly List<ScanTab> _tabs = [];
    readonly TrashQueue _trash = new();
    int _active; // 0 home
    DispatcherTimer? _timer;
    bool _scanAsAdmin;
    readonly HashSet<string> _selected = [];
    string? _focused;
    List<VolumeBrief> _volumes = [];

    public MainWindow()
    {
        InitializeComponent();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(CustomDragRegion);
        Title = "DiamondDisk";
        HiddenToggle.IsChecked = _prefs.ShowHidden;
        RefreshVolumes();
        Render();
        _timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(300) };
        _timer.Tick += (_, _) =>
        {
            if (_active == 0) RefreshVolumes();
            Render();
        };
        _timer.Start();
        var hwnd = WindowNative.GetWindowHandle(this);
        // keyboard
        Root.KeyDown += OnKey;
        Root.IsTabStop = true;
    }

    void OnKey(object sender, KeyRoutedEventArgs e)
    {
        var ctrl = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
            .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        if (!ctrl) return;
        if (e.Key == VirtualKey.T) { _active = 0; Render(); }
        if (e.Key == VirtualKey.W && _active > 0) CloseTab(_active);
        if (e.Key == VirtualKey.F && _active > 0) ShowSearch();
        if (e.Key == VirtualKey.R && _active > 0) StartRescan();
        if (e.Key == VirtualKey.I && _active > 0) ShowInspector();
        if (e.Key == (VirtualKey)188) ShowSettings(); // comma
        if (!ctrl && e.Key == VirtualKey.Enter && _active == 0) TriggerHomeScan();
        if (e.Key >= VirtualKey.Number1 && e.Key <= VirtualKey.Number9)
        {
            var n = e.Key - VirtualKey.Number0;
            _active = n == 1 ? 0 : Math.Min(_tabs.Count, n - 1);
            Render();
        }
    }

    void Render()
    {
        TabsPanel.Children.Clear();
        TabsPanel.Children.Add(TabButton("Home", 0, false));
        for (var i = 0; i < _tabs.Count; i++)
            TabsPanel.Children.Add(TabButton(_tabs[i].Title, i + 1, true));
        var plus = new Button { Content = "+", Margin = new Thickness(6, 0, 0, 0) };
        plus.Click += (_, _) => { _active = 0; Render(); };
        TabsPanel.Children.Add(plus);

        Body.Children.Clear();
        if (_active == 0) Body.Children.Add(BuildHome());
        else Body.Children.Add(BuildAnalysis(_tabs[_active - 1]));
    }

    FrameworkElement TabButton(string title, int index, bool closable)
    {
        var panel = new StackPanel { Orientation = Orientation.Horizontal };
        var btn = new Button { Content = title, Margin = new Thickness(2) };
        btn.Click += (_, _) => { _active = index; Render(); };
        panel.Children.Add(btn);
        if (closable)
        {
            var x = new Button { Content = "×" };
            x.Click += (_, _) => CloseTab(index);
            panel.Children.Add(x);
        }
        return panel;
    }

    void CloseTab(int index)
    {
        if (index <= 0 || index > _tabs.Count) return;
        _tabs[index - 1].Engine.Dispose();
        _tabs.RemoveAt(index - 1);
        _active = Math.Max(0, index - 1);
        Render();
    }

    void RefreshVolumes()
    {
        try { _volumes = Volumes.List(); }
        catch { _volumes = []; }
    }

    void TriggerHomeScan()
    {
        var chosen = HomeSelectionState.Chosen(_volumes, _selected, _focused);
        if (chosen.Count == 0) return;
        OpenScan(chosen.Select(v => v.Id).ToList(), HomeSelectionState.TargetLabel(chosen), _scanAsAdmin);
    }

    UIElement BuildHome()
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(340), MinWidth = 290, MaxWidth = 380 });

        var left = new ScrollViewer();
        var stack = new StackPanel { Padding = new Thickness(18), Spacing = 8 };
        stack.Children.Add(new TextBlock { Text = "◆ DiamondDisk", FontSize = 18, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        foreach (var vol in _volumes)
        {
            var row = new StackPanel { Spacing = 4, Padding = new Thickness(8) };
            var id = vol.Id;
            var isSelected = _focused == id || (_focused == null && vol.Id == _volumes[0].Id);
            if (isSelected) row.Background = new SolidColorBrush(Windows.UI.Color.FromArgb(32, 14, 165, 233));
            var name = new TextBlock { Text = vol.Name, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
            row.Children.Add(name);
            row.Children.Add(new ProgressBar { Minimum = 0, Maximum = 1, Value = vol.UsedBytes == 0 ? 0 : 0.5 });
            row.Children.Add(new TextBlock { Text = $"Used {_prefs.FormatBytes(vol.UsedBytes)}", Opacity = 0.7 });
            row.DoubleTapped += (_, _) => OpenScan([id], vol.Name, false);
            row.Tapped += (_, _) => { _focused = id; _selected.Clear(); _selected.Add(id); Render(); };
            stack.Children.Add(row);
        }
        var drop = new Border { BorderBrush = new SolidColorBrush(Microsoft.UI.Colors.Gray), BorderThickness = new Thickness(1), Padding = new Thickness(16), Margin = new Thickness(0, 12, 0, 0) };
        var dropStack = new StackPanel { Spacing = 8 };
        dropStack.Children.Add(new TextBlock { Text = "Drop folders or libraries here to scan" });
        var choose = new Button { Content = "Choose Folder(s)..." };
        choose.Click += async (_, _) =>
        {
            var picker = new Windows.Storage.Pickers.FolderPicker();
            picker.FileTypeFilter.Add("*");
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            var folder = await picker.PickSingleFolderAsync();
            if (folder != null) OpenScan([folder.Path], folder.Name, false);
        };
        dropStack.Children.Add(choose);
        drop.Child = dropStack;
        stack.Children.Add(drop);
        left.Content = stack;
        Grid.SetColumn(left, 0);
        grid.Children.Add(left);
        var divider = new Border { Background = new SolidColorBrush(Microsoft.UI.Colors.Gray), Width = 1 };
        Grid.SetColumn(divider, 1);
        grid.Children.Add(divider);

        var chosen = HomeSelectionState.Chosen(_volumes, _selected, _focused);
        var enabled = HomeSelectionState.ScanEnabled(_selected, _focused);
        var right = new StackPanel { VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center, Spacing = 12, Padding = new Thickness(16) };
        right.Children.Add(new TextBlock { Text = HomeSelectionState.Title(enabled).ToUpperInvariant(), Opacity = 0.7, HorizontalAlignment = HorizontalAlignment.Center });
        if (chosen.Count > 0)
        {
            right.Children.Add(new TextBlock { Text = HomeSelectionState.TargetLabel(chosen), FontSize = 18, HorizontalAlignment = HorizontalAlignment.Center });
            right.Children.Add(new TextBlock { Text = $"{_prefs.FormatBytes(chosen.Aggregate(0UL, (a, v) => a + v.UsedBytes))} used", Opacity = 0.7, HorizontalAlignment = HorizontalAlignment.Center });
        }
        var scan = new Button
        {
            Width = 140,
            Height = 140,
            CornerRadius = new CornerRadius(70),
            Content = "◆\nScan",
            IsEnabled = enabled,
            Background = new SolidColorBrush(_scanAsAdmin
                ? Windows.UI.Color.FromArgb(255, 245, 158, 11)
                : Windows.UI.Color.FromArgb(255, 14, 165, 233))
        };
        scan.Click += (_, _) => TriggerHomeScan();
        right.Children.Add(scan);
        var admin = new CheckBox { Content = "Scan as Administrator", IsChecked = _scanAsAdmin };
        admin.Checked += (_, _) => { _scanAsAdmin = true; Render(); };
        admin.Unchecked += (_, _) => { _scanAsAdmin = false; Render(); };
        right.Children.Add(admin);
        right.Children.Add(new TextBlock { Text = "100% Local · Metadata Only", Opacity = 0.6, HorizontalAlignment = HorizontalAlignment.Center });
        Grid.SetColumn(right, 2);
        grid.Children.Add(right);
        return grid;
    }

    void OpenScan(List<string> paths, string title, bool admin)
    {
        RustScannerEngine? engine = null;
        if (admin && !IsElevated())
            engine = TryElevatedScan(paths);
        engine ??= new RustScannerEngine(paths, _prefs.ExcludedPaths, (byte)Math.Clamp(_prefs.ThreadOverride, 0, 16));
        _tabs.Add(new ScanTab { Title = title, Engine = engine, Root = 1 });
        _active = _tabs.Count;
        Render();
    }

    static bool IsElevated()
    {
        using var id = System.Security.Principal.WindowsIdentity.GetCurrent();
        return new System.Security.Principal.WindowsPrincipal(id).IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator);
    }

    static RustScannerEngine? TryElevatedScan(List<string> paths)
    {
        var pipe = "DiamondDisk-" + Guid.NewGuid().ToString("N");
        using var server = new System.IO.Pipes.NamedPipeServerStream(pipe, System.IO.Pipes.PipeDirection.InOut, 1);
        var exe = Environment.ProcessPath ?? "DiamondDisk.exe";
        try
        {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo
            {
                FileName = exe,
                Arguments = "--helper-scan --pipe " + pipe + " " + string.Join(" ", paths.Select(p => $"\"{p}\"")),
                UseShellExecute = true,
                Verb = "runas"
            });
        }
        catch { return null; }
        var accept = server.WaitForConnectionAsync();
        if (!accept.Wait(TimeSpan.FromMinutes(10))) return null;
        using var reader = new StreamReader(server, Encoding.UTF8, false, 256, leaveOpen: true);
        var mapping = (reader.ReadLine() ?? "").Trim();
        var engine = string.IsNullOrEmpty(mapping) ? null : RustScannerEngine.OpenNamed(mapping);
        server.WriteByte(1);
        return engine;
    }

    UIElement BuildAnalysis(ScanTab tab)
    {
        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(38) });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Padding = new Thickness(8, 4, 8, 4) };
        bar.Children.Add(new TextBlock { Text = _prefs.Visualization, VerticalAlignment = VerticalAlignment.Center });
        var search = new Button { Content = "Search" }; search.Click += (_, _) => ShowSearch();
        bar.Children.Add(search);
        var hiddenBtn = new Button
        {
            Content = new FontIcon { FontFamily = new FontFamily("Segoe MDL2 Assets"), Glyph = "\uED1A", FontSize = 14, Opacity = _prefs.ShowHidden ? 1 : 0.45 },
        };
        ToolTipService.SetToolTip(hiddenBtn, _prefs.ShowHidden ? "Hide hidden files" : "Show hidden files");
        hiddenBtn.Click += (_, _) => { _prefs.ShowHidden = !_prefs.ShowHidden; _prefs.Save(); Render(); };
        bar.Children.Add(hiddenBtn);
        var rescan = new Button { Content = tab.Rescanning ? "…" : "Rescan", IsEnabled = !tab.Rescanning };
        rescan.Click += (_, _) => StartRescan();
        bar.Children.Add(rescan);
        var denied = tab.Engine.Denied();
        if (denied.Length > 0) bar.Children.Add(new TextBlock { Text = $"⚠ {denied.Length}", Foreground = new SolidColorBrush(Microsoft.UI.Colors.Orange) });
        root.Children.Add(bar);

        var split = new Grid();
        split.ColumnDefinitions.Add(new ColumnDefinition());
        split.ColumnDefinitions.Add(new ColumnDefinition());
        var prog = tab.Engine.Poll();
        var scanning = prog.State is 0 or 1;
        var viz = new Canvas { Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent) };
        DrawViz(viz, tab, scanning);
        if (scanning)
        {
            viz.Children.Add(new TextBlock
            {
                Text = $"Scanning… {prog.FilesScanned} files · {_prefs.FormatBytes(prog.BytesScanned)}\nCancel Scan (Esc)",
                Margin = new Thickness(24)
            });
        }
        Grid.SetColumn(viz, 0);
        split.Children.Add(viz);

        var explorer = new Grid();
        explorer.RowDefinitions.Add(new RowDefinition { Height = new GridLength(30) });
        explorer.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        var header = new StackPanel { Orientation = Orientation.Horizontal };
        var up = new Button { Content = "↑ Up" };
        up.Click += (_, _) =>
        {
            var s = tab.Engine.Summary(tab.Root);
            if (s != null && tab.Root != 1) tab.Root = Math.Max(1, s.Value.ParentId);
            Render();
        };
        header.Children.Add(up);
        header.Children.Add(new TextBlock { Text = tab.Engine.FullPath(tab.Root), VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(8, 0, 0, 0) });
        explorer.Children.Add(header);
        var list = new ListView();
        foreach (var child in tab.Engine.Children(tab.Root, 0, 500, _prefs.ShowHidden))
        {
            var row = new Grid();
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(88) });
            var label = _prefs.Truncation == "Middle" ? Layouts.MiddleTruncate(child.Name, 42) : child.Name;
            var nameRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            nameRow.Children.Add(new TextBlock { Text = label });
            if (child.IsHidden)
            {
                var mark = new FontIcon { FontFamily = new FontFamily("Segoe MDL2 Assets"), Glyph = "\uED1A", FontSize = 10, Opacity = 0.7, VerticalAlignment = VerticalAlignment.Top };
                ToolTipService.SetToolTip(mark, "Hidden");
                nameRow.Children.Add(mark);
            }
            row.Children.Add(nameRow);
            var size = new TextBlock { Text = _prefs.FormatBytes(child.Size), HorizontalAlignment = HorizontalAlignment.Right };
            Grid.SetColumn(size, 1);
            row.Children.Add(size);
            var item = new ListViewItem { Content = row, Tag = child };
            item.DoubleTapped += (_, _) => { if (child.IsDir) { tab.Root = child.Id; Render(); } };
            item.RightTapped += (_, _) =>
            {
                _trash.Mark(child.Id, child.Name, tab.Engine.FullPath(child.Id), child.Size, child.Flags, false, false);
                Render();
            };
            list.Items.Add(item);
        }
        Grid.SetRow(list, 1);
        explorer.Children.Add(list);
        Grid.SetColumn(explorer, 1);
        split.Children.Add(explorer);
        Grid.SetRow(split, 1);
        root.Children.Add(split);

        var footer = new StackPanel { Padding = new Thickness(8) };
        if (tab.Rescanning)
        {
            var rp = tab.Engine.RescanProgress();
            footer.Children.Add(new TextBlock { Text = $"Rescanning {tab.Engine.Name(tab.Root)}… {rp.FilesScanned} files · {_prefs.FormatBytes(rp.BytesScanned)}" });
            if (!tab.Engine.RescanBusy) tab.Rescanning = false;
        }
        footer.Children.Add(new TextBlock
        {
            Text = scanning
                ? ScanFooterFormatter.Scanning(prog.FilesScanned, prog.BytesScanned, _prefs.FormatBytes)
                : ScanFooterFormatter.Folder(tab.Engine.Summary(tab.Root)?.ItemCount ?? 0, tab.Engine.Summary(tab.Root)?.AllocatedBytes ?? 0, _prefs.FormatBytes)
        });
        var trashBar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        trashBar.Children.Add(new TextBlock { Text = $"Trash Queue · {_trash.Items.Count} marked", VerticalAlignment = VerticalAlignment.Center });
        var move = new Button { Content = "Move to Trash" };
        move.Click += (_, _) => RecycleMarked(tab);
        trashBar.Children.Add(move);
        footer.Children.Add(trashBar);
        Grid.SetRow(footer, 2);
        root.Children.Add(footer);
        return root;
    }

    void DrawViz(Canvas canvas, ScanTab tab, bool scanning)
    {
        var kids = tab.Engine.Children(tab.Root, 0, 80, _prefs.ShowHidden);
        var total = tab.Engine.Summary(tab.Root)?.AllocatedBytes ?? 0;
        canvas.Width = 480; canvas.Height = 420;
        if (_prefs.Visualization == "Treemap")
        {
            var tiles = Layouts.Squarify(kids.Select(k => (double)k.Size).ToList(), 0, 0, 480, 420);
            for (var i = 0; i < tiles.Count && i < kids.Count; i++)
            {
                var r = new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Width = Math.Max(0, tiles[i].W),
                    Height = Math.Max(0, tiles[i].H),
                    Fill = BrushFor(kids[i].Id)
                };
                Canvas.SetLeft(r, tiles[i].X);
                Canvas.SetTop(r, tiles[i].Y);
                canvas.Children.Add(r);
            }
        }
        else if (_prefs.Visualization == "Circle Packing")
        {
            var circles = Layouts.PackCircles(kids.Select(k => k.Size).ToList());
            for (var i = 0; i < circles.Count && i < kids.Count; i++)
            {
                var e = new Microsoft.UI.Xaml.Shapes.Ellipse
                {
                    Width = Math.Max(4, circles[i].R),
                    Height = Math.Max(4, circles[i].R),
                    Fill = BrushFor(kids[i].Id)
                };
                Canvas.SetLeft(e, 240 + circles[i].X);
                Canvas.SetTop(e, 210 + circles[i].Y);
                canvas.Children.Add(e);
            }
        }
        else if (_prefs.Visualization == "Icicle")
        {
            var cells = Layouts.Icicle(kids.Select(k => k.Size).ToList(), total, 480);
            for (var i = 0; i < cells.Count && i < kids.Count; i++)
            {
                var r = new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Width = Math.Max(0, cells[i].X1 - cells[i].X0),
                    Height = 48,
                    Fill = BrushFor(kids[i].Id)
                };
                Canvas.SetLeft(r, cells[i].X0);
                Canvas.SetTop(r, 40);
                canvas.Children.Add(r);
            }
        }
        else
        {
            var cx = 240.0; var cy = 210.0; var radius = 180.0;
            var arcs = Layouts.Sunburst(kids.Select(k => k.Size).ToList(), total);
            for (var i = 0; i < arcs.Count && i < kids.Count; i++)
            {
                var mid = (arcs[i].Start + arcs[i].End) / 2;
                var r = new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Width = 28,
                    Height = 28,
                    Fill = BrushFor(kids[i].Id)
                };
                Canvas.SetLeft(r, cx + Math.Cos(mid) * radius * 0.7);
                Canvas.SetTop(r, cy + Math.Sin(mid) * radius * 0.7);
                canvas.Children.Add(r);
            }
            canvas.Children.Add(new Microsoft.UI.Xaml.Shapes.Ellipse
            {
                Width = radius * 2 * 0.24,
                Height = radius * 2 * 0.24,
                Fill = new SolidColorBrush(Microsoft.UI.Colors.DarkSlateGray)
            });
            Canvas.SetLeft(canvas.Children[^1], cx - radius * 0.24);
            Canvas.SetTop(canvas.Children[^1], cy - radius * 0.24);
        }
        _ = scanning;
    }

    static SolidColorBrush BrushFor(uint id)
    {
        var h = id * 2654435761u;
        return new SolidColorBrush(Windows.UI.Color.FromArgb(255, (byte)((h >> 16) | 40), (byte)((h >> 8) | 40), (byte)(h | 80)));
    }

    void RecycleMarked(ScanTab tab)
    {
        foreach (var item in _trash.Items.ToList())
        {
            if (RecycleBin.Send(item.Path))
                tab.Engine.MarkDeleted(item.Id);
        }
        _trash.Items.Clear();
        Render();
    }

    async void ShowSearch()
    {
        if (_active <= 0) return;
        var tab = _tabs[_active - 1];
        var box = new TextBox { PlaceholderText = "Search" };
        var dlg = new ContentDialog { Title = "Search", Content = box, CloseButtonText = "Close", XamlRoot = Root.XamlRoot };
        await dlg.ShowAsync();
        var hits = tab.Engine.Search(box.Text ?? "", _prefs.ShowHidden);
        if (hits.Length > 0) tab.Root = hits[0];
        Render();
    }

    async void ShowInspector()
    {
        if (_active <= 0) return;
        var tab = _tabs[_active - 1];
        var path = tab.Engine.FullPath(tab.Root);
        ScannerNative.scanner_get_inspector_meta(path, out var meta);
        var dlg = new ContentDialog
        {
            Title = "File Inspector",
            Content = $"{path}\nAllocated {_prefs.FormatBytes(meta.AllocatedBytes)}\nLogical {_prefs.FormatBytes(meta.LogicalBytes)}",
            CloseButtonText = "Close",
            XamlRoot = Root.XamlRoot
        };
        await dlg.ShowAsync();
    }

    async void ShowSettings()
    {
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = "General · Scanner · Permissions · Appearance" });
        var hidden = new CheckBox { Content = "Show Hidden Files", IsChecked = _prefs.ShowHidden };
        panel.Children.Add(hidden);
        var dlg = new ContentDialog { Title = "Preferences", Content = panel, PrimaryButtonText = "Save", CloseButtonText = "Close", XamlRoot = Root.XamlRoot };
        if (await dlg.ShowAsync() == ContentDialogResult.Primary)
        {
            _prefs.ShowHidden = hidden.IsChecked == true;
            _prefs.Save();
            Render();
        }
    }

    void StartRescan()
    {
        if (_active <= 0) return;
        var tab = _tabs[_active - 1];
        if (RescanGate.IgnoreDuplicate(tab.Rescanning || tab.Engine.RescanBusy)) return;
        tab.Rescanning = true;
        var id = tab.Root;
        Task.Run(() => tab.Engine.Rescan(id));
    }

    void OnVizSunburst(object s, RoutedEventArgs e) { _prefs.Visualization = "Sunburst"; _prefs.Save(); Render(); }
    void OnVizTreemap(object s, RoutedEventArgs e) { _prefs.Visualization = "Treemap"; _prefs.Save(); Render(); }
    void OnVizPack(object s, RoutedEventArgs e) { _prefs.Visualization = "Circle Packing"; _prefs.Save(); Render(); }
    void OnVizIcicle(object s, RoutedEventArgs e) { _prefs.Visualization = "Icicle"; _prefs.Save(); Render(); }
    void OnPaneSplit(object s, RoutedEventArgs e) { _prefs.PaneLayout = "Split"; _prefs.Save(); Render(); }
    void OnPaneLeft(object s, RoutedEventArgs e) { _prefs.PaneLayout = "Left"; _prefs.Save(); Render(); }
    void OnPaneRight(object s, RoutedEventArgs e) { _prefs.PaneLayout = "Right"; _prefs.Save(); Render(); }
    void OnBrowserTree(object s, RoutedEventArgs e) { _prefs.Browser = "Tree"; _prefs.Save(); Render(); }
    void OnBrowserList(object s, RoutedEventArgs e) { _prefs.Browser = "List"; _prefs.Save(); Render(); }
    void OnBrowserIcon(object s, RoutedEventArgs e) { _prefs.Browser = "Icon"; _prefs.Save(); Render(); }
    void OnToggleHidden(object s, RoutedEventArgs e) { _prefs.ShowHidden = HiddenToggle.IsChecked; _prefs.Save(); Render(); }
    void OnTruncMiddle(object s, RoutedEventArgs e) { _prefs.Truncation = "Middle"; _prefs.Save(); Render(); }
    void OnTruncTail(object s, RoutedEventArgs e) { _prefs.Truncation = "Tail"; _prefs.Save(); Render(); }
    void OnTruncScroll(object s, RoutedEventArgs e) { _prefs.Truncation = "Scroll Name"; _prefs.Save(); Render(); }
}

sealed class ScanTab
{
    public string Title { get; set; } = "";
    public required RustScannerEngine Engine { get; set; }
    public uint Root { get; set; }
    public bool Rescanning { get; set; }
}

static class RecycleBin
{
    const uint FO_DELETE = 3;
    const ushort FOF_ALLOWUNDO = 0x40;
    const ushort FOF_NOCONFIRMATION = 0x10;

    [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    struct SHFILEOPSTRUCT
    {
        public IntPtr hwnd;
        public uint wFunc;
        public string pFrom;
        public string? pTo;
        public ushort fFlags;
        public bool fAnyOperationsAborted;
        public IntPtr hNameMappings;
        public string? lpszProgressTitle;
    }

    [System.Runtime.InteropServices.DllImport("shell32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    static extern int SHFileOperation(ref SHFILEOPSTRUCT op);

    public static bool Send(string path)
    {
        var op = new SHFILEOPSTRUCT
        {
            wFunc = FO_DELETE,
            pFrom = path + "\0\0",
            fFlags = (ushort)(FOF_ALLOWUNDO | FOF_NOCONFIRMATION)
        };
        return SHFileOperation(ref op) == 0;
    }
}
