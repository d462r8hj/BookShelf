using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace BookShelf;

public static class Program
{
    [STAThread]
    public static void Main()
    {
        Step("main");
        try
        {
            WinRT.ComWrappersSupport.InitializeComWrappers();
            Step("comwrappers");
            Application.Start(p =>
            {
                Step("start");
                var context = new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread());
                SynchronizationContext.SetSynchronizationContext(context);
                _ = new App();
                Step("app");
            });
        }
        catch (Exception error)
        {
            App.Log(error);
            throw;
        }
    }

    /// Writes a start-up step to the log when BOOKSHELF_TRACE is set.
    public static void Step(string name)
    {
        if (Environment.GetEnvironmentVariable("BOOKSHELF_TRACE") == null) return;
        Directory.CreateDirectory(App.DataRoot);
        File.AppendAllText(Path.Combine(App.DataRoot, "trace.log"), $"{DateTime.Now:O} {name}\n");
    }
}
