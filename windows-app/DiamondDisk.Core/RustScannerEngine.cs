using System.Runtime.InteropServices;
using System.Text;

namespace DiamondDisk.Core;

public sealed class ScanNode
{
    public uint Id { get; init; }
    public string Name { get; init; } = "";
    public ulong Size { get; init; }
    public ushort Flags { get; init; }
    public bool IsDir => (Flags & ScannerNative.FlagDir) != 0;
    public bool IsVirtual => (Flags & ScannerNative.FlagVirtual) != 0;
    public bool IsHidden => (Flags & ScannerNative.FlagHidden) != 0;
}

public sealed class RustScannerEngine : IDisposable
{
    IntPtr _handle;

    public RustScannerEngine(IReadOnlyList<string> targets, IReadOnlyList<string> excludes, byte threads)
    {
        var tPtrs = AllocUtf8(targets);
        var ePtrs = AllocUtf8(excludes);
        try
        {
            var cfg = new ScannerNative.ScanConfig
            {
                TargetPaths = tPtrs.arr,
                TargetCount = (nuint)targets.Count,
                ExcludePaths = ePtrs.arr,
                ExcludeCount = (nuint)excludes.Count,
                ThreadCount = threads
            };
            _handle = ScannerNative.scanner_start(ref cfg);
        }
        finally
        {
            FreeUtf8(tPtrs);
            FreeUtf8(ePtrs);
        }
        if (_handle == IntPtr.Zero) throw new InvalidOperationException("scanner_start failed");
    }

    RustScannerEngine(IntPtr handle) => _handle = handle;

    public static RustScannerEngine? OpenNamed(string mappingName)
    {
        var h = ScannerNative.scanner_open_mmap_named(mappingName);
        return h == IntPtr.Zero ? null : new RustScannerEngine(h);
    }

    public bool WriteNamedSnapshot(string mappingName) =>
        ScannerNative.scanner_write_snapshot_named(_handle, mappingName);

    public ScannerNative.ScanProgress Poll()
    {
        ScannerNative.scanner_poll_progress(_handle, out var p);
        return p;
    }

    public void Cancel() => ScannerNative.scanner_cancel(_handle);

    public List<ScanNode> Children(uint parent, uint offset, uint limit, bool hidden)
    {
        var nodes = new ScannerNative.FileNode[limit];
        var ids = new uint[limit];
        var n = (int)ScannerNative.scanner_get_children(_handle, parent, offset, limit, hidden, nodes, ids);
        var list = new List<ScanNode>(n);
        for (var i = 0; i < n; i++)
            list.Add(new ScanNode { Id = ids[i], Name = Name(ids[i]), Size = nodes[i].SizeBytes, Flags = nodes[i].Flags });
        return list;
    }

    public int ChildCount(uint parent, bool hidden) => (int)ScannerNative.scanner_get_child_count(_handle, parent, hidden);

    public string Name(uint id) => ReadUtf8((buf, len) => ScannerNative.scanner_get_node_name(_handle, id, buf, len));
    public string FullPath(uint id) => ReadUtf8((buf, len) => ScannerNative.scanner_get_full_path(_handle, id, buf, len));

    public ScannerNative.NodeSummary? Summary(uint id) =>
        ScannerNative.scanner_get_node_summary(_handle, id, out var s) ? s : null;

    public uint[] Search(string q, bool hidden)
    {
        var ids = new uint[80];
        var n = (int)ScannerNative.scanner_search(_handle, q, 0, 0, hidden, 80, ids);
        return ids.Take(n).ToArray();
    }

    public bool MarkDeleted(uint id) => ScannerNative.scanner_mark_deleted(_handle, id);
    public bool Rescan(uint id) => ScannerNative.scanner_rescan_node(_handle, id);
    public ScannerNative.RescanProgress RescanProgress()
    {
        ScannerNative.scanner_poll_rescan_progress(_handle, out var p);
        return p;
    }
    public bool RescanBusy => ScannerNative.scanner_rescan_in_progress(_handle);

    public uint[] Denied()
    {
        var n = (int)ScannerNative.scanner_get_denied_nodes(_handle, 0, 0, []);
        var ids = new uint[n];
        if (n > 0) ScannerNative.scanner_get_denied_nodes(_handle, 0, (uint)n, ids);
        return ids;
    }

    public T WithNativeHandle<T>(Func<IntPtr, T> body) => body(_handle);

    public void Dispose()
    {
        if (_handle != IntPtr.Zero)
        {
            ScannerNative.scanner_free(_handle);
            _handle = IntPtr.Zero;
        }
    }

    static string ReadUtf8(Func<byte[], nuint, nuint> reader)
    {
        var buf = new byte[4096];
        var n = (int)reader(buf, (nuint)buf.Length);
        n = Math.Min(n, buf.Length);
        return Encoding.UTF8.GetString(buf, 0, n);
    }

    static (IntPtr arr, IntPtr[] ptrs) AllocUtf8(IReadOnlyList<string> items)
    {
        var ptrs = new IntPtr[items.Count];
        for (var i = 0; i < items.Count; i++)
            ptrs[i] = Marshal.StringToCoTaskMemUTF8(items[i]);
        var arr = Marshal.AllocHGlobal(IntPtr.Size * Math.Max(1, items.Count));
        for (var i = 0; i < items.Count; i++)
            Marshal.WriteIntPtr(arr, i * IntPtr.Size, ptrs[i]);
        return (arr, ptrs);
    }

    static void FreeUtf8((IntPtr arr, IntPtr[] ptrs) mem)
    {
        foreach (var p in mem.ptrs) Marshal.FreeCoTaskMem(p);
        Marshal.FreeHGlobal(mem.arr);
    }
}
