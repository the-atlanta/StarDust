using Microsoft.UI.Xaml;
using Stardust.Client;

namespace Stardust.App;

public partial class App : Application
{
    private Window? _window;

    // Менеджер телеметрии живёт всё время работы приложения (статический холд).
    private static TelemetryManager? _telemetry;

    // Один ID у обоих дизайнов: на панели задач это одна группа.
    [System.Runtime.InteropServices.DllImport("shell32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    private static extern int SetCurrentProcessExplicitAppUserModelID(string id);

    public App()
    {
        SetCurrentProcessExplicitAppUserModelID("Stardust.Launcher");
        // Двойной бэкенд (HyperDX/Rustrak): фоновая петля выбора, очередь cap 256.
        _telemetry = Telemetry.Start();
        // Интерфейс русский: даты и числа тоже.
        System.Globalization.CultureInfo.DefaultThreadCurrentCulture =
            System.Globalization.CultureInfo.CurrentCulture = System.Globalization.CultureInfo.GetCultureInfo("ru-RU");
        InitializeComponent();
        // Ошибка в обработчике UI не должна закрывать лаунчер: пишем и живём дальше.
        UnhandledException += (_, e) =>
        {
            Telemetry.CaptureError(e.Exception, "unhandled");
            e.Handled = true;
            File.AppendAllText(Path.Combine(Path.GetTempPath(), "stardust-winui.log"),
                $"{DateTime.Now:O} {e.Exception}{Environment.NewLine}");
        };
        TaskScheduler.UnobservedTaskException += (_, e) =>
        {
            Telemetry.CaptureError(e.Exception, "unobserved-task");
            e.SetObserved();
        };
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        WinStyle.Apply(Resources);
        _window = new MainWindow();
        _window.Activate();
    }
}
