using System.IO.Pipes;
using System.Text;
using DiamondDisk.Core;

namespace DiamondDisk;

static class HelperScan
{
    public static void Run(string[] args)
    {
        string? pipe = null;
        var paths = new List<string>();
        for (var i = 0; i < args.Length; i++)
        {
            if (args[i] == "--pipe" && i + 1 < args.Length) { pipe = args[++i]; continue; }
            if (args[i].StartsWith('-') || args[i].EndsWith("DiamondDisk.exe", StringComparison.OrdinalIgnoreCase) || args[i].EndsWith("DiamondDisk.dll", StringComparison.OrdinalIgnoreCase))
                continue;
            if (args[i].Contains('\\') || args[i].Contains(':')) paths.Add(args[i].Trim('"'));
        }
        if (paths.Count == 0) paths.Add("C:\\");
        using var engine = new RustScannerEngine(paths, [], 0);
        while (engine.Poll().State < 2) Thread.Sleep(20);
        if (pipe == null) return;
        var mapping = "Local\\DiamondDisk-" + Guid.NewGuid().ToString("N");
        if (!engine.WriteNamedSnapshot(mapping)) return;
        using var client = new NamedPipeClientStream(".", pipe, PipeDirection.InOut);
        client.Connect(15000);
        var payload = Encoding.UTF8.GetBytes(mapping + "\n");
        client.Write(payload, 0, payload.Length);
        client.Flush();
        client.ReadByte(); // GUI holds OpenFileMapping before helper exits
    }
}
