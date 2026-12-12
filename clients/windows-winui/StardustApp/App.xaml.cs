using Microsoft.UI.Xaml;

namespace Stardust.App;

public partial class App : Application
{
    private Window? _window;

    // Один ID у обоих дизайнов: на панели задач это одна группа.
    [System.Runtime.InteropServices.DllImport("shell32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    private static extern int SetCurrentProcessExplicitAppUserModelID(string id);

    public App()
    {
        SetCurrentProcessExplicitAppUserModelID("Stardust.Launcher");
        // Интерфейс русский: даты и числа тоже.
        System.Globalization.CultureInfo.DefaultThreadCurrentCulture =
            System.Globalization.CultureInfo.CurrentCulture = System.Globalization.CultureInfo.GetCultureInfo("ru-RU");
        InitializeComponent();
        // Ошибка в обработчике UI не должна закрывать лаунчер: пишем и живём дальше.
        UnhandledException += (_, e) =>
        {
            e.Handled = true;
            File.AppendAllText(Path.Combine(Path.GetTempPath(), "stardust-winui.log"),
                $"{DateTime.Now:O} {e.Exception}{Environment.NewLine}");
        };
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        WinStyle.Apply(Resources);
        _window = new MainWindow();
        _window.Activate();
    }
}
