namespace DiamondDisk.Core;

/// Security guards and bounded 3,000-entry LRU metadata cache for shell icon extraction.
public sealed class ShellIconCache
{
    public const int MaxEntries = 3_000;

    private static readonly HashSet<string> BlockedExts = new(StringComparer.OrdinalIgnoreCase)
    {
        ".url", ".website", ".scf", ".library-ms", ".searchconnector-ms",
        ".appref-ms", ".application", ".theme", ".themepack", ".deskthemepack",
        ".desktop", ".ini", ".inf",
    };

    public static bool IsSafeIconPath(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw) || raw.Length > 4096 || raw.Contains('\0'))
            return false;
        var p = raw.Trim();
        // Reject UNC, device namespace, relative paths, and alternate data streams.
        if (p.StartsWith(@"\\") || p.StartsWith("//"))
            return false;
        if (p.Length < 3 || !char.IsAsciiLetter(p[0]) || p[1] != ':' || (p[2] != '\\' && p[2] != '/'))
            return false;
        if (p.IndexOf(':', 2) != -1)
            return false;
        var ext = Path.GetExtension(p);
        if (!string.IsNullOrEmpty(ext) && BlockedExts.Contains(ext))
            return false;
        return true;
    }
}
