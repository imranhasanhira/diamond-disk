namespace DiamondDisk.Core;

public sealed class TrashQueue
{
    public List<(uint Id, string Name, string Path, ulong Size, ushort Flags)> Items { get; } = [];

    public bool Mark(uint id, string name, string path, ulong size, ushort flags, bool readOnly, bool ejected)
    {
        if (ScannerNative.scanner_evaluate_safety(path, flags, readOnly, ejected) == 2)
            return false;
        if (Items.Any(i => i.Id == id || i.Path == path)) return false;
        Items.RemoveAll(i => i.Path.StartsWith(path.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase));
        Items.Add((id, name, path, size, flags));
        return true;
    }
}
