using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace Stardust.App.Views;

/// <summary>Ядро недоступно — экран на всё окно, как в макете и на маке:
/// без ядра не работает ни один раздел, поэтому меню не показываем.</summary>
internal sealed class CoreDownView : StackPanel
{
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

        var report = Ui.Text(details, 12);
        report.FontFamily = new Microsoft.UI.Xaml.Media.FontFamily("Cascadia Mono");
        report.IsTextSelectionEnabled = true;
        var copy = new HyperlinkButton { Content = "Скопировать" };
        copy.Click += (_, _) =>
        {
            var package = new DataPackage();
            package.SetText(details);
            Clipboard.SetContent(package);
        };
        var diagnostics = new Expander
        {
            Header = "Диагностика",
            Content = Ui.Col(8, report, copy),
            Width = 460,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };

        var retry = Ui.Button("Повторить", shell.StartAsync, accent: true);
        retry.Width = 280;

        var logs = Ui.Button("Открыть логи", () => ShowLogs(details));
        logs.Width = 280;

        foreach (var item in new FrameworkElement[] { logo, title, text, diagnostics, retry, logs })
        {
            item.HorizontalAlignment = HorizontalAlignment.Center;
            Children.Add(item);
        }
    }

    private static readonly List<string> Attempts = [];

    private async Task ShowLogs(string details)
    {
        var text = "Лаунчер:\n" + string.Join('\n', Attempts) + "\n\nЯдро (core.log):\n" + CoreTail();
        var view = Ui.Text(text, 12);
        view.FontFamily = new Microsoft.UI.Xaml.Media.FontFamily("Cascadia Mono");
        view.IsTextSelectionEnabled = true;
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot,
            Title = "Логи",
            Content = new ScrollViewer { Content = view, Height = 360 },
            PrimaryButtonText = "Скопировать",
            CloseButtonText = "Закрыть",
        };
        dialog.Resources["ContentDialogMaxWidth"] = 820.0;
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
        {
            var package = new DataPackage();
            package.SetText(text);
            Clipboard.SetContent(package);
        }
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
            return string.Join('\n', new StreamReader(stream).ReadToEnd().Split('\n').Skip(1).TakeLast(150));
        }
        catch (IOException)
        {
            return "Файла лога ядра пока нет.";
        }
    }
}
