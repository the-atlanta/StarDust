using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Xaml;
using Stardust.App.ViewModels;
using Stardust.Client;

namespace Stardust.App;

public partial class App : Application
{
    private Window? _window;

    public App()
    {
        InitializeComponent();

        var isMock = Environment.GetCommandLineArgs()
            .Skip(1)
            .Any(argument => string.Equals(argument, "--mock", StringComparison.OrdinalIgnoreCase));

        var services = new ServiceCollection();
        if (isMock)
        {
            services.AddSingleton<ILauncherBackend, MockLauncherBackend>();
        }
        else
        {
            services.AddSingleton<ILauncherBackend>(_ => new GrpcLauncherBackend());
        }

        services.AddSingleton(provider =>
            new ShellViewModel(provider.GetRequiredService<ILauncherBackend>(), isMock));
        Services = services.BuildServiceProvider();
    }

    /// <summary>Контейнер для страниц, которые создаёт Frame без DI.</summary>
    public static IServiceProvider Services { get; private set; } = null!;

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        _window = new MainWindow();
        _window.Activate();
    }
}
