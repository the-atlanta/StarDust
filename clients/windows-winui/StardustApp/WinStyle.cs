using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace Stardust.App;

/// <summary>Два отдельных облика: Windows 11 (Mica, скругления) и Windows 10
/// (акрил, прямые углы, значки MDL2). Выбор по версии системы;
/// STARDUST_WIN_STYLE=10|11 переопределяет для проверки.</summary>
internal static class WinStyle
{
    public static bool Ten { get; } = Environment.GetEnvironmentVariable("STARDUST_WIN_STYLE") switch
    {
        "10" => true,
        "11" => false,
        _ => !OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000),
    };

    public static CornerRadius Radius(double eleven) => new(Ten ? 0 : eleven);

    /// <summary>Переопределения ресурсов — до создания первого окна.</summary>
    public static void Apply(ResourceDictionary resources)
    {
        if (!Ten) return;
        var none = new CornerRadius(0);
        resources["ControlCornerRadius"] = none;
        resources["OverlayCornerRadius"] = none;
        resources["NavigationViewContentGridCornerRadius"] = none;
        resources["SymbolThemeFontFamily"] = new FontFamily("Segoe MDL2 Assets");
        resources["ContentControlThemeFontFamily"] = new FontFamily("Segoe UI");
    }

    public static SystemBackdrop Backdrop() => Ten ? new DesktopAcrylicBackdrop() : new MicaBackdrop();
}
