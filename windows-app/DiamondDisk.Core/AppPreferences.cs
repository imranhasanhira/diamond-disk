using System.Text.Json;

namespace DiamondDisk.Core;

public sealed class AppPreferences
{
    public bool SizeBinary { get; set; }
    public bool ShowHidden { get; set; } = true;
    public bool DefaultTrash { get; set; } = true;
    public List<string> ExcludedPaths { get; set; } = [];
    public int ThreadOverride { get; set; }
    public string Palette { get; set; } = "Vibrant";
    public string Theme { get; set; } = "System";
    public string BackgroundStyle { get; set; } = "Mist";
    public int LargeFileMinMb { get; set; } = 500;
    public bool ConfirmBeforeClean { get; set; } = true;
    public string Visualization { get; set; } = "Sunburst";
    public string PaneLayout { get; set; } = "Split";
    public string Browser { get; set; } = "Tree";
    public string Truncation { get; set; } = "Middle";

    public static string FilePath =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DiamondDisk", "prefs.json");

    public static AppPreferences Load()
    {
        try
        {
            if (File.Exists(FilePath))
                return JsonSerializer.Deserialize<AppPreferences>(File.ReadAllText(FilePath)) ?? new AppPreferences();
        }
        catch { }
        return new AppPreferences();
    }

    public void Save()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
        File.WriteAllText(FilePath, JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true }));
    }

    public string FormatBytes(ulong bytes)
    {
        double div = SizeBinary ? 1024 : 1000;
        string[] units = SizeBinary ? ["B", "KiB", "MiB", "GiB", "TiB"] : ["B", "KB", "MB", "GB", "TB"];
        double v = bytes;
        var i = 0;
        while (v >= div && i < units.Length - 1) { v /= div; i++; }
        return i == 0 ? $"{bytes} B" : $"{v:0.00} {units[i]}";
    }
}
