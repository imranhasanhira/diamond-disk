using System.Runtime.InteropServices;

namespace DiamondDisk.Core;

public static class ScannerNative
{
    public const ushort FlagDir = 1 << 0;
    public const ushort FlagHidden = 1 << 1;
    public const ushort FlagSymlink = 1 << 2;
    public const ushort FlagVirtual = 1 << 7;
    public const ushort FlagPackage = 1 << 8;
    public const ushort FlagPartial = 1 << 9;
    public const ushort FlagBloat = 1 << 10;
    public const ushort FlagCloudPlaceholder = 1 << 11;

    [StructLayout(LayoutKind.Sequential)]
    public struct ScanConfig
    {
        public IntPtr TargetPaths;
        public nuint TargetCount;
        public IntPtr ExcludePaths;
        public nuint ExcludeCount;
        public byte ThreadCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct FileNode
    {
        public ulong SizeBytes;
        public uint Parent;
        public uint NameOffset;
        public ushort NameLen;
        public ushort Flags;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct ScanProgress
    {
        public ulong FilesScanned;
        public ulong BytesScanned;
        public ulong TotalVolumeUsedBytes;
        public uint PermissionDeniedCount;
        public byte State;
        public int ErrorCode;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct NodeSummary
    {
        public ulong AllocatedBytes;
        public uint ItemCount;
        public uint ParentId;
        public ushort Flags;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct RescanProgress
    {
        public ulong FilesScanned;
        public ulong BytesScanned;
        public byte Running;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct LivePreviewNode
    {
        public uint NameOffset;
        public ushort NameLen;
        public byte Depth;
        public byte ParentIdx;
        public ulong Bytes;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct InspectorMeta
    {
        public ulong AllocatedBytes;
        public ulong LogicalBytes;
        public ulong Inode;
        public uint LinkCount;
        public long CreatedEpoch;
        public long ModifiedEpoch;
        public uint ModeOrAttrs;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct VolumeInfoC
    {
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 512)]
        public byte[] MountPath;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)]
        public byte[] DisplayName;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 64)]
        public byte[] Filesystem;
        public ulong TotalBytes;
        public ulong UsedBytes;
        public ulong FreeBytes;
        public ulong PurgeableBytes;
        public byte MediaClass;
        public byte ReadOnly;
        public byte RecommendedThreads;
        public byte Pad;
    }

    public static string Utf8Z(byte[]? bytes)
    {
        if (bytes == null || bytes.Length == 0) return "";
        var n = Array.IndexOf(bytes, (byte)0);
        if (n < 0) n = bytes.Length;
        return System.Text.Encoding.UTF8.GetString(bytes, 0, n);
    }

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern uint scanner_version();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_list_volumes([Out] VolumeInfoC[]? output, nuint maxCount);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr scanner_start(ref ScanConfig config);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern void scanner_poll_progress(IntPtr handle, out ScanProgress progress);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_poll_live_preview(IntPtr handle, [Out] LivePreviewNode[] nodes, nuint maxNodes, byte[] nameBuf, nuint nameBufLen);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern void scanner_cancel(IntPtr handle);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern void scanner_free(IntPtr handle);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_get_children(IntPtr handle, uint parent, uint offset, uint limit, [MarshalAs(UnmanagedType.I1)] bool hidden, [Out] FileNode[] nodes, [Out] uint[] ids);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_get_child_count(IntPtr handle, uint parent, [MarshalAs(UnmanagedType.I1)] bool hidden);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_get_node_name(IntPtr handle, uint id, byte[] buf, nuint len);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_get_full_path(IntPtr handle, uint id, byte[] buf, nuint len);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool scanner_get_node_summary(IntPtr handle, uint id, out NodeSummary summary);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_search(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string query, ulong minSize, ushort flags, [MarshalAs(UnmanagedType.I1)] bool hidden, uint max, [Out] uint[] ids);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool scanner_mark_deleted(IntPtr handle, uint id);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool scanner_rescan_node(IntPtr handle, uint id);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern void scanner_poll_rescan_progress(IntPtr handle, out RescanProgress progress);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool scanner_rescan_in_progress(IntPtr handle);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint scanner_get_denied_nodes(IntPtr handle, uint offset, uint limit, [Out] uint[] ids);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern byte scanner_evaluate_safety([MarshalAs(UnmanagedType.LPUTF8Str)] string path, ushort flags, [MarshalAs(UnmanagedType.I1)] bool readOnly, [MarshalAs(UnmanagedType.I1)] bool ejected);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool scanner_get_inspector_meta([MarshalAs(UnmanagedType.LPUTF8Str)] string path, out InspectorMeta meta);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool scanner_write_snapshot_named(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string mappingName);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr scanner_open_mmap_named([MarshalAs(UnmanagedType.LPUTF8Str)] string mappingName);

    // === Care Suite Async & Sync FFI ===
    [StructLayout(LayoutKind.Sequential)]
    public struct CareProgress
    {
        public byte State;
        public ulong Done;
        public ulong Total;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 64)]
        public byte[] Phase;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)]
        public byte[] Current;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    public delegate int CareTrashCallback([MarshalAs(UnmanagedType.LPUTF8Str)] string path);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern void scanner_free_string(IntPtr ptr);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern byte care_task_poll(IntPtr handle, out CareProgress progress);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern void care_task_cancel(IntPtr handle);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_task_poll_partial_json(IntPtr handle, ulong lastSeenGen, out ulong outGen);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_task_take_result_json(IntPtr handle);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern void care_task_free(IntPtr handle);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_junk_scan();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_junk_clean(IntPtr[] ids, nuint count, CareTrashCallback? trashCb);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_space_summary(IntPtr scanHandle, [MarshalAs(UnmanagedType.LPUTF8Str)] string? rootPath);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_large_files(IntPtr scanHandle, ulong minBytes, uint maxResults);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_duplicates(ulong minBytes, uint maxGroups);

    /// <summary>Returns AppsInventory JSON object: { apps, sumAppBytes, folderTotalBytes, utilitiesBytes, unaccountedBytes, otherBytes, permissionDenied }.</summary>
    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_apps_list();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_leftovers_scan();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_trash_leftovers(IntPtr[] paths, nuint count, CareTrashCallback? trashCb);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern ulong care_reclaimable_bytes_for_path([MarshalAs(UnmanagedType.LPUTF8Str)] string path);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_list_startup_json();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_set_startup_item([MarshalAs(UnmanagedType.LPUTF8Str)] string id, int enabled);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_uninstall_app([MarshalAs(UnmanagedType.LPUTF8Str)] string id, CareTrashCallback? trashCb);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_get_protection_json();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_local_advice_json([MarshalAs(UnmanagedType.LPUTF8Str)] string question);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_save_feedback_json(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string kind,
        byte rating,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string message,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string email,
        int includeSys);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_list_local_snapshots_json([MarshalAs(UnmanagedType.LPUTF8Str)] string mountPath);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_get_whitelist_json();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern byte care_add_whitelist_entry([MarshalAs(UnmanagedType.LPUTF8Str)] string entry);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern byte care_remove_whitelist_entry([MarshalAs(UnmanagedType.LPUTF8Str)] string entry);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_get_operation_history_json(uint limit);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern byte care_clear_operation_history();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_inspect_worktree_json([MarshalAs(UnmanagedType.LPUTF8Str)] string path);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_list_maintenance_tasks_json();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_run_maintenance_task_json([MarshalAs(UnmanagedType.LPUTF8Str)] string id);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_purge_scan();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_start_installers_scan();

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr care_inspect_app_removal_json([MarshalAs(UnmanagedType.LPUTF8Str)] string id);

    [DllImport("scanner_core.dll", CallingConvention = CallingConvention.Cdecl)]
    public static extern byte care_is_allowed_external_url([MarshalAs(UnmanagedType.LPUTF8Str)] string url);
}
