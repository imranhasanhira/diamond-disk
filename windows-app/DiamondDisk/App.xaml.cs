using Microsoft.UI.Xaml;

namespace DiamondDisk;

public partial class App : Application
{
    Window? _window;

    public App()
    {
        InitializeComponent();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        DiamondDisk.Core.Volumes.LoadNative();
        var cmd = Environment.GetCommandLineArgs();
        if (cmd.Contains("--helper-scan"))
        {
            HelperScan.Run(cmd);
            Exit();
            return;
        }
        _window = new MainWindow();
        _window.Activate();
    }
}
