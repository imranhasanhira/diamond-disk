namespace DiamondDisk.Core;

public readonly record struct VolumeBrief(string Id, string Name, ulong UsedBytes, ulong TotalBytes = 0);

public static class HomeSelectionState
{
    public static bool ScanEnabled(IReadOnlyCollection<string> selected, string? focused) =>
        selected.Count > 0 || focused != null;

    public static string Title(bool hasTarget) =>
        hasTarget ? "Ready to Scan" : "Select a Drive or Folder";

    public static string TargetLabel(IReadOnlyList<VolumeBrief> chosen) => chosen.Count switch
    {
        0 => "",
        1 => chosen[0].Name,
        _ => $"{chosen.Count} Drives Selected"
    };

    public static List<VolumeBrief> Chosen(IReadOnlyList<VolumeBrief> volumes, ISet<string> selected, string? focused)
    {
        var picked = volumes.Where(v => selected.Contains(v.Id)).ToList();
        if (picked.Count > 0) return picked;
        if (focused != null)
        {
            var hit = volumes.FirstOrDefault(v => v.Id == focused);
            if (hit.Id != null) return [hit];
        }
        return [];
    }
}
