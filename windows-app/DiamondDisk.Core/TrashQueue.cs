namespace DiamondDisk.Core;

public sealed record TrashQueueEntry(
    uint Id,
    string Name,
    string Path,
    ulong Size,
    ushort Flags,
    string? TabId = null);

/// Window-level Trash Queue keyed by canonical path with ancestor/descendant deduplication.
public sealed class TrashQueue
{
    public List<TrashQueueEntry> Items { get; } = [];

    public ulong TotalBytes => Items.Aggregate(0UL, (acc, i) => acc + i.Size);

    private static string Norm(string p) => p.TrimEnd('\\', '/');

    public bool Mark(uint id, string name, string path, ulong size, ushort flags, bool readOnly, bool ejected, string? tabId = null)
    {
        if (ScannerNative.scanner_evaluate_safety(path, flags, readOnly, ejected) == 2)
            return false;
        var norm = Norm(path);
        // Reject exact duplicate (case-insensitive on Windows).
        if (Items.Any(i => string.Equals(Norm(i.Path), norm, StringComparison.OrdinalIgnoreCase)))
            return false;
        // Reject if an ancestor directory is already staged.
        if (Items.Any(i => norm.StartsWith(Norm(i.Path) + "\\", StringComparison.OrdinalIgnoreCase)))
            return false;
        // Collapse any staged descendants under this newly staged ancestor.
        Items.RemoveAll(i => Norm(i.Path).StartsWith(norm + "\\", StringComparison.OrdinalIgnoreCase));
        Items.Add(new TrashQueueEntry(id, name, path, size, flags, tabId));
        return true;
    }

    public bool Unmark(string path)
    {
        var norm = Norm(path);
        return Items.RemoveAll(i => string.Equals(Norm(i.Path), norm, StringComparison.OrdinalIgnoreCase)) > 0;
    }

    public void Clear() => Items.Clear();
}
