using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;

namespace Stardust.App.Views;

/// <summary>Ядро недоступно — как на маке: последние строки диагностики видны
/// сразу, «Показать всё» разворачивает журнал на месте, без окон поверх.</summary>
internal sealed class CoreDownView : StackPanel
{
    private const double Column = 560;
    private static readonly List<string> Attempts = [];

    public CoreDownView(MainWindow shell, string details)
    {
        Attempts.Add(details.Split('\n')[0]);
        if (Attempts.Count > 50) Attempts.RemoveAt(0);
        Spacing = 12;
        Padding = new Thickness(24);
        HorizontalAlignment = HorizontalAlignment.Center;
        VerticalAlignment = VerticalAlignment.Center;

        var logo = Art.Logo(72);
        var title = Ui.Text("Ядро недоступно", 22, bold: true);
        var text = Ui.Text("Локальное ядро Stardust не отвечает.", dim: true);
        var retry = Ui.Button("Повторить", shell.StartAsync, accent: true);
        retry.Width = 220;
        foreach (var item in new FrameworkElement[] { logo, title, text, retry })
        {
            item.HorizontalAlignment = HorizontalAlignment.Center;
            Children.Add(item);
        }
        Children.Add(Diagnostics(details));
    }

    private static StackPanel Diagnostics(string details)
    {
        var full = details + "\n\nПопытки лаунчера:\n" + string.Join('\n', Attempts) + "\n\ncore.log:\n" + CoreTail();
        var view = Ui.Text(details, 11, dim: true);
        view.FontFamily = new FontFamily("Cascadia Mono");
        view.IsTextSelectionEnabled = true;
        var box = new Border
        {
            Child = new ScrollViewer { Content = view, MaxHeight = 220, Padding = new Thickness(12) },
            CornerRadius = WinStyle.Radius(10),
            Background = Ui.Res("SubtleFillColorSecondaryBrush"),
        };

        var all = false;
        var toggle = new HyperlinkButton { Content = "Показать всё" };
        toggle.Click += (_, _) =>
        {
            all = !all;
            view.Text = all ? full : details;
            toggle.Content = all ? "Свернуть" : "Показать всё";
        };
        var copy = new HyperlinkButton { Content = "Скопировать" };
        copy.Click += (_, _) =>
        {
            var package = new DataPackage();
            package.SetText(full);
            Clipboard.SetContent(package);
        };

        var caption = Ui.Text("Диагностика", 12, bold: true, dim: true);
        caption.VerticalAlignment = VerticalAlignment.Center;
        var panel = Ui.Col(4, Ui.Split(caption, Ui.Row(8, toggle, copy)), box);
        panel.Width = Column;
        panel.Margin = new Thickness(0, 12, 0, 0);
        return panel;
    }

    /// <summary>Хвост файла, который пишет ядро (секреты оно вырезает само).</summary>
    private static string CoreTail()
    {
        var root = Environment.GetEnvironmentVariable("STARDUST_DATA_DIR")
            ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "stardust", "launcher", "data");
        var path = Path.Combine(root, "logs", "core.log");
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            stream.Seek(-Math.Min(stream.Length, 32 * 1024), SeekOrigin.End);
            return string.Join('\n', new StreamReader(stream).ReadToEnd().Split('\n').Skip(1).TakeLast(100));
        }
        catch (IOException)
        {
            return "Файла лога ядра пока нет.";
        }
    }
}
