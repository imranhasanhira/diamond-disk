using DiamondDisk.Core;
using Xunit;

public class HomeTests
{
    [Fact]
    public void HomeSummaryAndEnablement()
    {
        Assert.False(HomeSelectionState.ScanEnabled([], null));
        Assert.Equal("Select a Drive or Folder", HomeSelectionState.Title(false));
        var vols = new[] { new VolumeBrief("C:\\", "Windows", 10), new VolumeBrief("D:\\", "Data", 4) };
        var chosen = HomeSelectionState.Chosen(vols, new HashSet<string>(), "C:\\");
        Assert.Equal("Windows", HomeSelectionState.TargetLabel(chosen));
        Assert.True(HomeSelectionState.ScanEnabled([], "C:\\"));
    }
}

public class VisualizationTests
{
    [Fact]
    public void LayoutsHandleZeroWithoutNaN()
    {
        Assert.Empty(Layouts.Squarify([], 0, 0, 100, 80));
        Assert.Empty(Layouts.Sunburst([], 0));
        Assert.Empty(Layouts.Icicle([], 0, 100));
        Assert.Empty(Layouts.PackCircles([]));
        Assert.Empty(Layouts.BubblePhysicsLayout([], 400, 300));
        var bubbles = Layouts.BubblePhysicsLayout([500, 200, 50, 0], 640, 480);
        Assert.Equal(4, bubbles.Count);
        foreach (var b in bubbles)
        {
            Assert.True(double.IsFinite(b.X) && double.IsFinite(b.Y) && double.IsFinite(b.R));
            Assert.True(b.R > 0);
        }
        foreach (var r in Layouts.Squarify([10, 20, 5], 0, 0, 200, 100))
        {
            Assert.False(double.IsNaN(r.W) || double.IsNaN(r.H));
            Assert.True(r.W >= 0 && r.H >= 0);
        }
        Assert.Contains("1500000", ScanFooterFormatter.Scanning(1_500_000, 4096, b => $"{b} B").Replace(",", "").Replace(".", "").Replace(" ", "").Replace("\u00a0", ""));
        Assert.Equal("—", ScanFooterFormatter.Selected(null, null, b => b.ToString()));
    }
}

public class PreviewHandoffTests
{
    [Fact]
    public void PreviewHandoffReloadsWhenEngineChanges()
    {
        var preview = new DisplayKey(1, 3, 1);
        var real = new DisplayKey(2, 4, 1);
        Assert.True(PreviewHandoff.NeedsReload(preview, real));
        Assert.False(PreviewHandoff.NeedsReload(real, real));
    }
}

public class RescanTests
{
    [Fact]
    public void DuplicateRescanIsIgnored()
    {
        Assert.True(RescanGate.IgnoreDuplicate(true));
        Assert.False(RescanGate.IgnoreDuplicate(false));
    }
}

public class NativeSmokeTests
{
    [Fact]
    public void ScannerVersionIsNonZero()
    {
        Volumes.LoadNative();
        Assert.True(ScannerNative.scanner_version() > 0);
        Assert.True(ScannerNative.scanner_list_volumes(null, 0) > 0);
    }
}

public class SafetyExportTests
{
    [Fact]
    public void MiddleTruncateKeepsEnds()
    {
        var t = Layouts.MiddleTruncate("a-very-long-filename-example.bin", 12);
        Assert.Contains("…", t);
        Assert.StartsWith("a", t);
    }
}
