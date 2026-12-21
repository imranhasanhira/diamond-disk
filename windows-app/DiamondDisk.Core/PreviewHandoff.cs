namespace DiamondDisk.Core;

public readonly record struct DisplayKey(int EngineId, int Generation, uint Root);

public static class PreviewHandoff
{
    public static bool NeedsReload(DisplayKey oldKey, DisplayKey newKey) => oldKey != newKey;
}
