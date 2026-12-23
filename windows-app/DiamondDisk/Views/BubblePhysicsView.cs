using DiamondDisk.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.UI;

namespace DiamondDisk.Views;

/// <summary>
/// Interactive Bubble Physics canvas shared by Space Map and the Analyzer visualization switcher.
/// </summary>
public sealed class BubblePhysicsView : UserControl
{
    readonly Canvas _canvas = new();
    IReadOnlyList<SpaceBubbleDto> _bubbles = [];
    Func<ulong, string> _formatBytes = b => $"{b} B";
    Action<SpaceBubbleDto>? _onSelect;

    static readonly Color[] Palette =
    [
        Color.FromArgb(220, 56, 189, 248),
        Color.FromArgb(220, 129, 140, 248),
        Color.FromArgb(220, 52, 211, 153),
        Color.FromArgb(220, 251, 191, 36),
        Color.FromArgb(220, 244, 114, 182),
        Color.FromArgb(220, 167, 139, 250),
    ];

    public BubblePhysicsView()
    {
        Content = _canvas;
        SizeChanged += (_, _) => Redraw();
    }

    public void SetData(IReadOnlyList<SpaceBubbleDto> bubbles, Func<ulong, string> formatBytes, Action<SpaceBubbleDto>? onSelect = null)
    {
        _bubbles = bubbles;
        _formatBytes = formatBytes;
        _onSelect = onSelect;
        Redraw();
    }

    void Redraw()
    {
        _canvas.Children.Clear();
        var w = ActualWidth > 0 ? ActualWidth : 640;
        var h = ActualHeight > 0 ? ActualHeight : 420;
        if (_bubbles.Count == 0) return;

        var layout = Layouts.BubblePhysicsLayout(_bubbles.Select(b => b.Size).ToList(), w, h);
        for (var i = 0; i < _bubbles.Count; i++)
        {
            var b = _bubbles[i];
            var (cx, cy, r) = layout[i];
            var color = b.Kind == "other" ? Color.FromArgb(180, 148, 163, 184) : Palette[i % Palette.Length];

            var ellipse = new Ellipse
            {
                Width = r * 2,
                Height = r * 2,
                Fill = new SolidColorBrush(color),
                Stroke = new SolidColorBrush(Color.FromArgb(120, 255, 255, 255)),
                StrokeThickness = 1.5
            };
            Canvas.SetLeft(ellipse, cx - r);
            Canvas.SetTop(ellipse, cy - r);

            var label = new StackPanel
            {
                Width = Math.Max(40, r * 1.7),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            label.Children.Add(new TextBlock
            {
                Text = Layouts.MiddleTruncate(b.Name, Math.Max(6, (int)(r / 4.2))),
                FontSize = Math.Clamp(r * 0.22, 10, 15),
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                Foreground = new SolidColorBrush(Color.FromArgb(255, 255, 255, 255)),
                TextAlignment = TextAlignment.Center
            });
            label.Children.Add(new TextBlock
            {
                Text = _formatBytes(b.Size),
                FontSize = Math.Clamp(r * 0.17, 9, 12),
                Foreground = new SolidColorBrush(Color.FromArgb(230, 255, 255, 255)),
                TextAlignment = TextAlignment.Center
            });
            if (b.Reclaimable >= 50UL * 1024 * 1024)
            {
                label.Children.Add(new TextBlock
                {
                    Text = $"-{_formatBytes(b.Reclaimable)}",
                    FontSize = 9,
                    Foreground = new SolidColorBrush(Color.FromArgb(255, 254, 215, 170)),
                    TextAlignment = TextAlignment.Center
                });
            }

            var host = new Grid { Width = r * 2, Height = r * 2 };
            host.Children.Add(ellipse);
            host.Children.Add(label);
            ToolTipService.SetToolTip(host, $"{b.Name} — {_formatBytes(b.Size)}");
            var captured = b;
            host.Tapped += (_, _) => _onSelect?.Invoke(captured);
            Canvas.SetLeft(host, cx - r);
            Canvas.SetTop(host, cy - r);
            _canvas.Children.Add(host);
        }
    }
}
