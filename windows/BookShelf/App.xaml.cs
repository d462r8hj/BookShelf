using Microsoft.UI.Xaml;

namespace BookShelf;

public partial class App : Application
{
    private Window? window;

    public static string DataRoot { get; } = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "BookShelf");

    public App()
    {
        AppDomain.CurrentDomain.UnhandledException += (_, e) => Log(e.ExceptionObject as Exception);
        try
        {
            InitializeComponent();
        }
        catch (Exception error)
        {
            Log(error);
            throw;
        }
        UnhandledException += (_, e) => Log(e.Exception);
    }

    /// <summary>Appends an error to crash.log in the data folder.</summary>
    public static void Log(Exception? error)
    {
        try
        {
            Directory.CreateDirectory(DataRoot);
            File.AppendAllText(Path.Combine(DataRoot, "crash.log"), $"{DateTime.Now:O} {error}\n\n");
        }
        catch
        {
            // Nothing left to do.
        }
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        try
        {
            Program.Step("launched");
            window = new MainWindow();
            Program.Step("window");
            window.Activate();
            Program.Step("activated");
        }
        catch (Exception error)
        {
            Log(error);
            throw;
        }
    }
}
