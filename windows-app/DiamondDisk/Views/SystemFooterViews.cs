using System.Diagnostics;
using DiamondDisk.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DiamondDisk.Views;

public sealed class SpeedView : UserControl
{
    readonly Action<string, bool> _toast;
    readonly StackPanel _list = new() { Spacing = 6, Padding = new Thickness(18) };
    List<StartupItemDto> _items = [];

    public SpeedView(Action<string, bool> toast)
    {
        _toast = toast;
        var root = new StackPanel();
        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18) };
        header.Children.Add(new TextBlock { Text = "Speed", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        var refresh = new Button { Content = "Refresh" };
        refresh.Click += (_, _) => Load();
        header.Children.Add(refresh);
        root.Children.Add(header);
        root.Children.Add(new ScrollViewer { Content = _list });
        Content = root;
        Loaded += (_, _) => Load();
    }

    void Load()
    {
        _items = CareClient.ListStartupItems();
        _list.Children.Clear();
        foreach (var item in _items)
        {
            var row = new Grid { ColumnSpacing = 10 };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var info = new StackPanel();
            info.Children.Add(new TextBlock { Text = $"{item.Name} ({item.Impact})", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            info.Children.Add(new TextBlock { Text = item.Location, FontSize = 11, Opacity = 0.65 });
            Grid.SetColumn(info, 0);
            row.Children.Add(info);

            var toggle = new ToggleSwitch { IsOn = item.Enabled, IsEnabled = item.CanToggle };
            var id = item.Id;
            toggle.Toggled += (_, _) =>
            {
                try
                {
                    CareClient.SetStartupItem(id, toggle.IsOn);
                    _toast(toggle.IsOn ? "Enabled — takes effect next start" : "Disabled — takes effect next start", false);
                }
                catch (Exception ex) { _toast(ex.Message, true); }
            };
            Grid.SetColumn(toggle, 1);
            row.Children.Add(toggle);
            _list.Children.Add(row);
        }
    }
}

public sealed class AppsView : UserControl
{
    readonly AppPreferences _prefs;
    readonly Action<string, bool> _toast;
    readonly TextBlock _subtitle = new() { Opacity = 0.75 };
    readonly TextBox _search = new() { PlaceholderText = "Search apps…", Width = 200 };
    readonly ComboBox _sort = new() { Width = 115 };
    readonly StackPanel _list = new() { Spacing = 4, Padding = new Thickness(18) };
    readonly Button _trashLeftoversBtn = new() { Content = "Move Selected to Recycle Bin", IsEnabled = false };
    readonly HashSet<string> _selectedLeftovers = [];
    bool _showLeftovers;
    AppsInventoryDto? _inv;
    LeftoversReportDto? _leftovers;

    public AppsView(AppPreferences prefs, Action<string, bool> toast)
    {
        _prefs = prefs;
        _toast = toast;

        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var header = new StackPanel { Spacing = 8, Padding = new Thickness(18) };
        var topRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        var title = new StackPanel();
        title.Children.Add(new TextBlock { Text = "Applications", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        title.Children.Add(_subtitle);
        topRow.Children.Add(title);
        var appsTab = new Button { Content = "Installed Apps" };
        appsTab.Click += (_, _) => { _showLeftovers = false; Draw(); };
        var leftTab = new Button { Content = "Leftovers & Migration" };
        leftTab.Click += (_, _) => { _showLeftovers = true; _ = LoadLeftoversAsync(); };
        topRow.Children.Add(appsTab);
        topRow.Children.Add(leftTab);
        header.Children.Add(topRow);

        var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        _search.TextChanged += (_, _) => Draw();
        tools.Children.Add(_search);
        foreach (var s in new[] { "Size", "Name", "Updated", "Installed" }) _sort.Items.Add(s);
        _sort.SelectedIndex = 0;
        _sort.SelectionChanged += (_, _) => Draw();
        tools.Children.Add(_sort);
        var refresh = new Button { Content = "Refresh" };
        refresh.Click += (_, _) => _ = _showLeftovers ? LoadLeftoversAsync() : LoadAppsAsync();
        tools.Children.Add(refresh);
        header.Children.Add(tools);
        Grid.SetRow(header, 0);
        root.Children.Add(header);

        var sv = new ScrollViewer { Content = _list };
        Grid.SetRow(sv, 1);
        root.Children.Add(sv);

        var footer = new StackPanel { Orientation = Orientation.Horizontal, Padding = new Thickness(18, 8, 18, 12) };
        _trashLeftoversBtn.Click += (_, _) => _ = TrashSelectedLeftoversAsync();
        footer.Children.Add(_trashLeftoversBtn);
        Grid.SetRow(footer, 2);
        root.Children.Add(footer);

        Content = root;
        Loaded += (_, _) => _ = LoadAppsAsync();
    }

    async Task LoadAppsAsync()
    {
        _subtitle.Text = "Scanning installed applications…";
        try
        {
            _inv = await CareClient.ListAppsAsync();
            _subtitle.Text = $"{_inv.Apps.Count} apps · {_prefs.FormatBytes(_inv.SumAppBytes)} in apps";
            Draw();
        }
        catch (Exception ex) { _toast(ex.Message, true); }
    }

    async Task LoadLeftoversAsync()
    {
        _subtitle.Text = "Checking migration folders & stale app data…";
        try
        {
            _leftovers = await CareClient.ScanLeftoversAsync();
            _selectedLeftovers.Clear();
            _subtitle.Text = $"{_leftovers.Items.Count} leftover item(s) · {_prefs.FormatBytes(_leftovers.TotalBytes)}";
            Draw();
        }
        catch (Exception ex) { _toast(ex.Message, true); }
    }

    void Draw()
    {
        _list.Children.Clear();
        _trashLeftoversBtn.Visibility = _showLeftovers ? Visibility.Visible : Visibility.Collapsed;
        if (_showLeftovers)
        {
            foreach (var item in _leftovers?.Items ?? [])
            {
                var cb = new CheckBox
                {
                    IsChecked = _selectedLeftovers.Contains(item.Path),
                    Content = $"{item.Name} [Review] — {_prefs.FormatBytes(item.Size)} · {item.Reason}"
                };
                var p = item.Path;
                cb.Checked += (_, _) => { _selectedLeftovers.Add(p); _trashLeftoversBtn.IsEnabled = _selectedLeftovers.Count > 0; };
                cb.Unchecked += (_, _) => { _selectedLeftovers.Remove(p); _trashLeftoversBtn.IsEnabled = _selectedLeftovers.Count > 0; };
                _list.Children.Add(cb);
            }
            _trashLeftoversBtn.IsEnabled = _selectedLeftovers.Count > 0;
            return;
        }

        var q = _search.Text.Trim().ToLowerInvariant();
        var filtered = (_inv?.Apps ?? []).Where(a => q.Length == 0 || a.Name.ToLowerInvariant().Contains(q));
        var sorted = _sort.SelectedIndex switch
        {
            1 => filtered.OrderBy(a => a.Name, StringComparer.OrdinalIgnoreCase),
            2 => filtered.OrderByDescending(a => a.Updated ?? 0),
            3 => filtered.OrderByDescending(a => a.Installed ?? 0),
            _ => filtered.OrderByDescending(a => a.Size ?? 0)
        };
        foreach (var app in sorted)
        {
            var row = new Grid { ColumnSpacing = 10 };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(130) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(88) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(110) });

            var info = new StackPanel();
            info.Children.Add(new TextBlock { Text = app.Name, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            info.Children.Add(new TextBlock { Text = $"{(app.Version != null ? $"v{app.Version}" : "")} {(app.Publisher ?? "")}".Trim(), FontSize = 11, Opacity = 0.65 });
            Grid.SetColumn(info, 0);
            row.Children.Add(info);

            var dates = new TextBlock { Text = $"Inst. {WinUiHelpers.YearOnly(app.Installed ?? 0)} / Upd. {WinUiHelpers.ShortDate(app.Updated ?? 0)}", FontSize = 11, Opacity = 0.75, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(dates, 1);
            row.Children.Add(dates);

            var sz = new TextBlock { Text = app.Size.HasValue ? _prefs.FormatBytes(app.Size.Value) : "—", HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(sz, 2);
            row.Children.Add(sz);

            if (app.CanUninstall)
            {
                var btn = new Button { Content = "Uninstall", HorizontalAlignment = HorizontalAlignment.Right };
                var id = app.Id;
                btn.Click += (_, _) =>
                {
                    var res = CareClient.UninstallApp(id);
                    _toast(res.Message, !res.Ok);
                };
                Grid.SetColumn(btn, 3);
                row.Children.Add(btn);
            }
            else
            {
                var pill = new TextBlock { Text = app.UninstallReason == "system" ? "System" : "Protected", Opacity = 0.65, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
                Grid.SetColumn(pill, 3);
                row.Children.Add(pill);
            }
            _list.Children.Add(row);
        }
    }

    async Task TrashSelectedLeftoversAsync()
    {
        if (_selectedLeftovers.Count == 0) return;
        var res = await CareClient.TrashLeftoversAsync(_selectedLeftovers.ToList());
        _toast($"Moved {res.Trashed} item(s) to Recycle Bin ({res.Failed} failed)", res.Failed > 0);
        await LoadLeftoversAsync();
    }
}

public sealed class ProtectionView : UserControl
{
    readonly StackPanel _body = new() { Spacing = 8, Padding = new Thickness(18) };

    public ProtectionView()
    {
        var root = new StackPanel();
        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(18) };
        header.Children.Add(new TextBlock { Text = "Protection", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        var refresh = new Button { Content = "Refresh" };
        refresh.Click += (_, _) => Load();
        header.Children.Add(refresh);
        root.Children.Add(header);
        root.Children.Add(_body);
        Content = root;
        Loaded += (_, _) => Load();
    }

    void Load()
    {
        _body.Children.Clear();
        var st = CareClient.GetProtectionStatus();
        if (st == null)
        {
            _body.Children.Add(new TextBlock { Text = "Protection status unavailable." });
            return;
        }
        _body.Children.Add(new TextBlock { Text = $"{st.Provider} — Score {st.Score}/100", FontSize = 16, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        var fw = st.Firewall switch { true => "On", false => "Off", null => "Unknown" };
        var rt = st.Realtime switch { true => "On", false => "Off", null => "Unknown" };
        _body.Children.Add(new TextBlock { Text = $"Enabled: {(st.Enabled ? "Yes" : "No")} · Realtime: {rt} · Firewall: {fw}" });
        if (st.DefinitionsUpdated is > 0)
            _body.Children.Add(new TextBlock { Text = $"Definitions updated: {WinUiHelpers.ShortDate(st.DefinitionsUpdated.Value)}", Opacity = 0.75 });
        foreach (var note in st.Notes)
            _body.Children.Add(new TextBlock { Text = $"• {note}", Opacity = 0.8 });
    }
}

public sealed class FeedbackView : UserControl
{
    readonly Action<string, bool> _toast;
    readonly ComboBox _kind = new() { Width = 160 };
    readonly TextBox _message = new() { AcceptsReturn = true, Height = 120, PlaceholderText = "Write feedback (saved locally, 100% offline)…" };
    readonly TextBox _email = new() { PlaceholderText = "Optional email" };

    public FeedbackView(Action<string, bool> toast)
    {
        _toast = toast;
        var root = new StackPanel { Padding = new Thickness(18), Spacing = 10, MaxWidth = 520 };
        root.Children.Add(new TextBlock { Text = "Feedback", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        foreach (var k in new[] { "Idea", "Bug", "Love" }) _kind.Items.Add(k);
        _kind.SelectedIndex = 0;
        root.Children.Add(_kind);
        root.Children.Add(_message);
        root.Children.Add(_email);
        var save = new Button { Content = "Save Feedback Locally" };
        save.Click += (_, _) =>
        {
            var kindCode = _kind.SelectedIndex switch { 1 => "bug", 2 => "love", _ => "idea" };
            var res = CareClient.SaveFeedback(kindCode, 5, _message.Text, _email.Text, true);
            _toast(res.Message, !res.Ok);
            if (res.Ok) _message.Text = "";
        };
        root.Children.Add(save);
        Content = root;
    }
}

public sealed class SupportView : UserControl
{
    public SupportView()
    {
        var root = new StackPanel { Padding = new Thickness(18), Spacing = 10, MaxWidth = 560 };
        root.Children.Add(new TextBlock { Text = "Support", FontSize = 22, FontWeight = Microsoft.UI.Text.FontWeights.Bold });
        root.Children.Add(new TextBlock { Text = "DiamondDisk runs 100% offline. No telemetry or file data ever leaves your computer.", TextWrapping = TextWrapping.Wrap, Opacity = 0.8 });
        root.Children.Add(new TextBlock { Text = "Troubleshooting", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        root.Children.Add(new TextBlock { Text = "• If a folder reports permission denied, re-run the scan as Administrator.", Opacity = 0.75 });
        root.Children.Add(new TextBlock { Text = "• Deleted items move to the Windows Recycle Bin so you can restore them anytime.", Opacity = 0.75 });
        var docs = new Button { Content = "Open Documentation" };
        docs.Click += (_, _) =>
        {
            const string url = "https://github.com/imranhasanhira/diamond-disk";
            if (CareClient.IsAllowedExternalUrl(url))
                try { Process.Start(new ProcessStartInfo(url) { UseShellExecute = true }); } catch { }
        };
        root.Children.Add(docs);
        Content = root;
    }
}
