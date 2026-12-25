using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DiamondDisk.Views;

/// Shared WinUI 3 panels for Planning 009 care depth, safety controls, and developer tools.
public static class CareToolsViews
{
    public static FrameworkElement BuildCleanupHistoryPanel(string historyJson, Action onClear)
    {
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = "Cleanup History", FontSize = 18, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        panel.Children.Add(new TextBlock { Text = string.IsNullOrWhiteSpace(historyJson) ? "No cleanup operations recorded yet." : historyJson, TextWrapping = TextWrapping.Wrap });
        var clear = new Button { Content = "Clear History" };
        clear.Click += (_, _) => onClear();
        panel.Children.Add(clear);
        return panel;
    }

    public static FrameworkElement BuildProtectedPathsPanel(IReadOnlyList<string> paths, Action<string> onAdd, Action<string> onRemove)
    {
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = "Protected Paths", FontSize = 14, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        foreach (var p in paths)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            row.Children.Add(new TextBlock { Text = p });
            var rm = new Button { Content = "Remove" };
            var captured = p;
            rm.Click += (_, _) => onRemove(captured);
            row.Children.Add(rm);
            panel.Children.Add(row);
        }
        var input = new TextBox { PlaceholderText = @"C:\path\to\protect or category:recycle-bin" };
        var add = new Button { Content = "Add" };
        add.Click += (_, _) => { if (!string.IsNullOrWhiteSpace(input.Text)) onAdd(input.Text.Trim()); };
        panel.Children.Add(input);
        panel.Children.Add(add);
        return panel;
    }

    public static FrameworkElement BuildSystemMaintenanceSection(IReadOnlyList<(string Id, string Name, string Description)> tasks, Action<string> onRun)
    {
        var panel = new StackPanel { Spacing = 6 };
        panel.Children.Add(new TextBlock { Text = "System Maintenance", FontSize = 14, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        foreach (var t in tasks)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            row.Children.Add(new TextBlock { Text = $"{t.Name} — {t.Description}" });
            var run = new Button { Content = "Run" };
            var id = t.Id;
            run.Click += (_, _) => onRun(id);
            row.Children.Add(run);
            panel.Children.Add(row);
        }
        return panel;
    }

    public static FrameworkElement BuildWorktreeInspectorCard(string verdict, string detail)
    {
        var panel = new StackPanel { Spacing = 4 };
        panel.Children.Add(new TextBlock { Text = "Git Worktree Inspector", FontSize = 13, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        panel.Children.Add(new TextBlock { Text = verdict });
        panel.Children.Add(new TextBlock { Text = detail });
        return panel;
    }

    public static FrameworkElement BuildUninstallReviewPanel(string appName, Action onConfirm)
    {
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = $"Uninstall Review — {appName}", FontSize = 16, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        panel.Children.Add(new TextBlock { Text = "Run the native uninstaller first, then review leftover AppData paths. Browser profiles, VM libraries, and shared folders are kept by default.", TextWrapping = TextWrapping.Wrap });
        var btn = new Button { Content = "Run Uninstaller & Review Data" };
        btn.Click += (_, _) => onConfirm();
        panel.Children.Add(btn);
        return panel;
    }

    public static FrameworkElement BuildProjectArtifactsCard() => new TextBlock { Text = "Project Artifacts" };
    public static FrameworkElement BuildInstallersCard() => new TextBlock { Text = "Installers" };
    public static FrameworkElement BuildStorageInsightsCard() => new TextBlock { Text = "Storage Insights" };
    public static FrameworkElement BuildSkippedFoldersBadge(int count) => new TextBlock { Text = $"Skipped Folders ({count})" };
    public static CheckBox BuildMatchesOnlyToggle(Action<bool> onChanged)
    {
        var cb = new CheckBox { Content = "Matches Only" };
        cb.Checked += (_, _) => onChanged(true);
        cb.Unchecked += (_, _) => onChanged(false);
        return cb;
    }
}
