using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Stardust.App;

/// <summary>Тосты и их история, как на маке: пилюля на 2,5 с и колокольчик на 20 записей.</summary>
internal static class Notify
{
    private const int Keep = 20;
    private static readonly List<(string Text, DateTime At)> History = [];

    public static Grid Host { get; } = new() { HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 8, 16, 0) };
    public static int Unread { get; private set; }
    public static event Action? Changed;

    public static void Toast(string text)
    {
        History.Insert(0, (text, DateTime.Now));
        if (History.Count > Keep) History.RemoveAt(Keep);
        Unread++;
        Changed?.Invoke();

        var pill = new Border
        {
            Child = Ui.Row(8, Art.Icon("", 14), Ui.Text(text)),
            Padding = new Thickness(14, 9, 14, 9),
            CornerRadius = WinStyle.Radius(18),
            BorderThickness = new Thickness(1),
            BorderBrush = Ui.Res("SurfaceStrokeColorFlyoutBrush"),
            Background = Ui.Res("AcrylicInAppFillColorDefaultBrush"),
        };
        Host.Children.Clear();
        Host.Children.Add(pill);
        var timer = Host.DispatcherQueue.CreateTimer();
        timer.Interval = TimeSpan.FromSeconds(2.5);
        timer.IsRepeating = false;
        timer.Tick += (_, _) => Host.Children.Remove(pill);
        timer.Start();
    }

    /// <summary>Открытие панели помечает всё прочитанным.</summary>
    public static UIElement Panel()
    {
        Unread = 0;
        Changed?.Invoke();
        var panel = Ui.Col(10, Ui.Text("Уведомления", 14, bold: true));
        panel.Width = 300;
        if (History.Count == 0) panel.Children.Add(Ui.Text("Уведомлений нет.", dim: true));
        foreach (var (text, at) in History.Take(5))
            panel.Children.Add(Ui.Col(0, Ui.Text(text), Ui.Text($"{at:HH:mm}", 11, dim: true)));
        if (History.Count > 5) panel.Children.Add(Ui.Text($"ещё {History.Count - 5}", 11, dim: true));
        return panel;
    }
}
