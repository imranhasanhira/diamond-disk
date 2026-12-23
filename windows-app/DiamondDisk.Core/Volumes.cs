using System.Runtime.InteropServices;

namespace DiamondDisk.Core;

public static class Volumes
{
    public static List<VolumeBrief> List()
    {
        var n = (int)ScannerNative.scanner_list_volumes(null, 0);
        if (n <= 0) return [];
        var raw = new ScannerNative.VolumeInfoC[n];
        for (var i = 0; i < n; i++)
        {
            raw[i].MountPath = new byte[512];
            raw[i].DisplayName = new byte[256];
            raw[i].Filesystem = new byte[64];
        }
        var got = (int)ScannerNative.scanner_list_volumes(raw, (nuint)n);
        var list = new List<VolumeBrief>(got);
        for (var i = 0; i < got; i++)
        {
            var id = ScannerNative.Utf8Z(raw[i].MountPath);
            var name = ScannerNative.Utf8Z(raw[i].DisplayName);
            list.Add(new VolumeBrief(id, string.IsNullOrEmpty(name) ? id : name, raw[i].UsedBytes, raw[i].TotalBytes));
        }
        return list;
    }

    public static void LoadNative()
    {
        var path = Path.Combine(AppContext.BaseDirectory, "scanner_core.dll");
        if (File.Exists(path)) NativeLibrary.Load(path);
    }
}
