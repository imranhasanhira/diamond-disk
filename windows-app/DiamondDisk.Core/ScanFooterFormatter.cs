namespace DiamondDisk.Core;

public static class ScanFooterFormatter
{
    public static string Scanning(ulong files, ulong bytes, Func<ulong, string> format) =>
        $"{files:N0} files · {format(bytes)}";

    public static string Folder(uint items, ulong bytes, Func<ulong, string> format) =>
        $"{items:N0} items · {format(bytes)}";

    public static string Selected(string? name, ulong? bytes, Func<ulong, string> format) =>
        name == null || bytes == null ? "—" : $"{name} · {format(bytes.Value)}";
}
