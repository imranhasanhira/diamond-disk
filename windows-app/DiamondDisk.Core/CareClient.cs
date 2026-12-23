using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace DiamondDisk.Core;

public sealed record JunkCategoryDto(
    string Id,
    string Name,
    string Description,
    string Icon,
    ulong Size,
    ulong Count,
    bool Safe,
    bool PermissionDenied,
    List<string> Locations);

public sealed record CleanResultDto(ulong Freed, ulong Removed, ulong Failed, List<string> Skipped);

public sealed record SpaceBubbleDto(string Name, string Path, ulong Size, string Kind, string Icon, ulong Reclaimable);

public sealed record SpaceSummaryDto(string Name, string Path, ulong Size, ulong Reclaimable, List<SpaceBubbleDto> Children);

public sealed record LargeFileDto(string Path, string Name, ulong Size, ulong Modified, ulong Accessed, string Kind);

public sealed record DuplicateFileDto(string Path, ulong Modified);

public sealed record DuplicateGroupDto(string Hash, ulong Size, List<DuplicateFileDto> Files)
{
    public ulong WastedBytes => Files.Count > 1 ? Size * (ulong)(Files.Count - 1) : 0;
}

public sealed record StartupItemDto(
    string Id,
    string Name,
    string Command,
    string Location,
    bool Enabled,
    string Impact,
    bool CanToggle,
    bool NeedsAdmin);

public sealed record InstalledAppDto(
    string Id,
    string Name,
    string? Version,
    string? Publisher,
    ulong? Size,
    ulong? Installed,
    ulong? Updated,
    ulong? LastUsed,
    string? Path,
    string? IconPath,
    bool CanUninstall,
    string? UninstallReason);

public sealed record AppsInventoryDto(
    List<InstalledAppDto> Apps,
    ulong SumAppBytes,
    ulong? FolderTotalBytes,
    ulong UtilitiesBytes,
    ulong UnaccountedBytes,
    ulong OtherBytes,
    bool PermissionDenied);

public sealed record LeftoverItemDto(
    string Path,
    string Name,
    string Kind,
    ulong Size,
    ulong LastModified,
    string Reason,
    bool Safe);

public sealed record LeftoversReportDto(List<LeftoverItemDto> Items, ulong TotalBytes, bool PermissionDenied);

public sealed record TrashLeftoverOutcomeDto(string Path, bool Ok, string Message);

public sealed record TrashLeftoversResultDto(ulong Trashed, ulong Failed, List<TrashLeftoverOutcomeDto> Outcomes);

public sealed record UninstallResultDto(bool Ok, string Message);

public sealed record ProtectionStatusDto(
    string Provider,
    bool Enabled,
    bool? Realtime,
    bool? Firewall,
    ulong? DefinitionsUpdated,
    ulong? LastScan,
    byte Score,
    List<string> Notes);

public sealed record AdvisorSuggestionDto(string Path, string Verdict, string Reason, string ActionHint);

public sealed record LocalAdviceDto(string Answer, List<AdvisorSuggestionDto> Suggestions);

public sealed record FeedbackResultDto(bool Ok, string? SavedPath, string? MailtoUrl, string Message);

public sealed record CareProgressDto(byte State, ulong Done, ulong Total, string Phase, string Current);

/// <summary>
/// Managed async bridge to scanner_core's offline Care Suite APIs.
/// Keeps a GC-pinned static trash callback wired to the Windows Recycle Bin.
/// </summary>
public static class CareClient
{
    static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNameCaseInsensitive = true
    };

    // GC-pinned delegate so native worker threads can safely invoke Recycle Bin moves.
    static readonly ScannerNative.CareTrashCallback RecycleBinCallback = path =>
    {
        if (string.IsNullOrEmpty(path)) return 4;
        if (!File.Exists(path) && !Directory.Exists(path)) return 3;
        try
        {
            return TrashQueue.MoveToRecycleBin(path) ? 0 : 1;
        }
        catch (UnauthorizedAccessException) { return 2; }
        catch { return 4; }
    };

    static string? TakeString(IntPtr ptr)
    {
        if (ptr == IntPtr.Zero) return null;
        try
        {
            return Marshal.PtrToStringUTF8(ptr);
        }
        finally
        {
            ScannerNative.scanner_free_string(ptr);
        }
    }

    static async Task<T> RunAsync<T>(
        Func<IntPtr> launch,
        Action<CareProgressDto>? onProgress,
        Action<string>? onPartialJson,
        CancellationToken ct)
    {
        var handle = launch();
        if (handle == IntPtr.Zero)
            throw new InvalidOperationException("Could not start task");
        try
        {
            ulong lastGen = 0;
            while (true)
            {
                if (ct.IsCancellationRequested)
                {
                    ScannerNative.care_task_cancel(handle);
                    ct.ThrowIfCancellationRequested();
                }

                var state = ScannerNative.care_task_poll(handle, out var p);
                onProgress?.Invoke(new CareProgressDto(
                    state,
                    p.Done,
                    p.Total,
                    ScannerNative.Utf8Z(p.Phase),
                    ScannerNative.Utf8Z(p.Current)));

                if (onPartialJson != null && state == 0)
                {
                    var partial = TakeString(ScannerNative.care_task_poll_partial_json(handle, lastGen, out var nextGen));
                    if (partial != null)
                    {
                        lastGen = nextGen;
                        onPartialJson(partial);
                    }
                }

                if (state != 0)
                {
                    if (state == 2) throw new OperationCanceledException();
                    var json = TakeString(ScannerNative.care_task_take_result_json(handle))
                        ?? throw new InvalidOperationException("Empty response from scanner core");
                    if (state == 3)
                        throw new InvalidOperationException(json);
                    return JsonSerializer.Deserialize<T>(json, JsonOpts)
                        ?? throw new InvalidOperationException("Failed to decode response");
                }
                await Task.Delay(90, ct).ConfigureAwait(false);
            }
        }
        finally
        {
            ScannerNative.care_task_free(handle);
        }
    }

    static IntPtr LaunchWithStringArray(IReadOnlyList<string> items, Func<IntPtr[], nuint, IntPtr> call)
    {
        var ptrs = new IntPtr[items.Count];
        try
        {
            for (var i = 0; i < items.Count; i++)
            {
                var bytes = Encoding.UTF8.GetBytes(items[i] + "\0");
                ptrs[i] = Marshal.AllocHGlobal(bytes.Length);
                Marshal.Copy(bytes, 0, ptrs[i], bytes.Length);
            }
            return call(ptrs, (nuint)ptrs.Length);
        }
        finally
        {
            foreach (var p in ptrs)
                if (p != IntPtr.Zero) Marshal.FreeHGlobal(p);
        }
    }

    public static Task<List<JunkCategoryDto>> ScanJunkAsync(Action<CareProgressDto>? onProgress = null, CancellationToken ct = default) =>
        RunAsync<List<JunkCategoryDto>>(() => ScannerNative.care_start_junk_scan(), onProgress, null, ct);

    public static Task<CleanResultDto> CleanJunkAsync(IReadOnlyList<string> ids, Action<CareProgressDto>? onProgress = null, CancellationToken ct = default) =>
        RunAsync<CleanResultDto>(
            () => LaunchWithStringArray(ids, (ptrs, n) => ScannerNative.care_start_junk_clean(ptrs, n, RecycleBinCallback)),
            onProgress,
            null,
            ct);

    public static Task<SpaceSummaryDto> SpaceSummaryAsync(
        string? rootPath = null,
        RustScannerEngine? scanEngine = null,
        Action<CareProgressDto>? onProgress = null,
        CancellationToken ct = default) =>
        RunAsync<SpaceSummaryDto>(
            () => scanEngine != null
                ? scanEngine.WithNativeHandle(h => ScannerNative.care_start_space_summary(h, rootPath))
                : ScannerNative.care_start_space_summary(IntPtr.Zero, rootPath),
            onProgress,
            null,
            ct);

    public static Task<List<LargeFileDto>> FindLargeFilesAsync(
        ulong minBytes,
        uint maxResults = 300,
        RustScannerEngine? scanEngine = null,
        Action<CareProgressDto>? onProgress = null,
        Action<List<LargeFileDto>>? onPartial = null,
        CancellationToken ct = default) =>
        RunAsync<List<LargeFileDto>>(
            () => scanEngine != null
                ? scanEngine.WithNativeHandle(h => ScannerNative.care_start_large_files(h, minBytes, maxResults))
                : ScannerNative.care_start_large_files(IntPtr.Zero, minBytes, maxResults),
            onProgress,
            onPartial == null ? null : json =>
            {
                try
                {
                    var list = JsonSerializer.Deserialize<List<LargeFileDto>>(json, JsonOpts);
                    if (list != null) onPartial(list);
                }
                catch { }
            },
            ct);

    public static Task<List<DuplicateGroupDto>> FindDuplicatesAsync(
        ulong minBytes = 1_048_576,
        uint maxGroups = 200,
        Action<CareProgressDto>? onProgress = null,
        CancellationToken ct = default) =>
        RunAsync<List<DuplicateGroupDto>>(() => ScannerNative.care_start_duplicates(minBytes, maxGroups), onProgress, null, ct);

    public static Task<AppsInventoryDto> ListAppsAsync(Action<CareProgressDto>? onProgress = null, CancellationToken ct = default) =>
        RunAsync<AppsInventoryDto>(() => ScannerNative.care_start_apps_list(), onProgress, null, ct);

    public static Task<LeftoversReportDto> ScanLeftoversAsync(Action<CareProgressDto>? onProgress = null, CancellationToken ct = default) =>
        RunAsync<LeftoversReportDto>(() => ScannerNative.care_start_leftovers_scan(), onProgress, null, ct);

    public static Task<TrashLeftoversResultDto> TrashLeftoversAsync(
        IReadOnlyList<string> paths,
        Action<CareProgressDto>? onProgress = null,
        CancellationToken ct = default) =>
        RunAsync<TrashLeftoversResultDto>(
            () => LaunchWithStringArray(paths, (ptrs, n) => ScannerNative.care_trash_leftovers(ptrs, n, RecycleBinCallback)),
            onProgress,
            null,
            ct);

    public static ulong ReclaimableBytesForPath(string path) => ScannerNative.care_reclaimable_bytes_for_path(path);

    public static List<StartupItemDto> ListStartupItems()
    {
        var json = TakeString(ScannerNative.care_list_startup_json());
        if (string.IsNullOrEmpty(json)) return [];
        return JsonSerializer.Deserialize<List<StartupItemDto>>(json, JsonOpts) ?? [];
    }

    public static List<StartupItemDto> SetStartupItem(string id, bool enabled)
    {
        var json = TakeString(ScannerNative.care_set_startup_item(id, enabled ? 1 : 0))
            ?? throw new InvalidOperationException("Could not update startup item");
        if (json.TrimStart().StartsWith('['))
            return JsonSerializer.Deserialize<List<StartupItemDto>>(json, JsonOpts) ?? [];
        throw new InvalidOperationException(json);
    }

    public static UninstallResultDto UninstallApp(string id)
    {
        var json = TakeString(ScannerNative.care_uninstall_app(id, RecycleBinCallback));
        if (string.IsNullOrEmpty(json)) return new UninstallResultDto(false, "Could not remove application");
        return JsonSerializer.Deserialize<UninstallResultDto>(json, JsonOpts)
            ?? new UninstallResultDto(false, "Could not remove application");
    }

    public static ProtectionStatusDto? GetProtectionStatus()
    {
        var json = TakeString(ScannerNative.care_get_protection_json());
        if (string.IsNullOrEmpty(json)) return null;
        return JsonSerializer.Deserialize<ProtectionStatusDto>(json, JsonOpts);
    }

    public static LocalAdviceDto GetLocalAdvice(string question)
    {
        var json = TakeString(ScannerNative.care_local_advice_json(question));
        if (string.IsNullOrEmpty(json))
            return new LocalAdviceDto("Run Smart Scan first to analyze your disk.", []);
        return JsonSerializer.Deserialize<LocalAdviceDto>(json, JsonOpts)
            ?? new LocalAdviceDto("Run Smart Scan first to analyze your disk.", []);
    }

    public static FeedbackResultDto SaveFeedback(string kind, byte rating, string message, string email, bool includeSys)
    {
        var json = TakeString(ScannerNative.care_save_feedback_json(kind, rating, message, email, includeSys ? 1 : 0));
        if (string.IsNullOrEmpty(json))
            return new FeedbackResultDto(false, null, null, "Could not save feedback");
        return JsonSerializer.Deserialize<FeedbackResultDto>(json, JsonOpts)
            ?? new FeedbackResultDto(false, null, null, "Could not save feedback");
    }

    public static bool IsAllowedExternalUrl(string url) => ScannerNative.care_is_allowed_external_url(url) != 0;
}
