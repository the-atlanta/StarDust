using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Stardust.Core.V1;
using Windows.ApplicationModel.DataTransfer;

namespace Stardust.App.Views;

/// <summary>Живой поток логов ядра; фильтры применяет ядро.</summary>
internal sealed class LogsView : PageView
{
    private const int Keep = 400;

    private readonly ComboBox _level = new() { ItemsSource = new[] { "Все уровни", "DEBUG+", "INFO+", "WARN+", "ERROR" }, SelectedIndex = 0 };
    private readonly TextBox _query = new() { PlaceholderText = "Поиск", Width = 260 };
    private readonly Queue<string> _lines = new();
    private readonly Queue<LogEntry> _pending = new();
    private readonly ToggleSwitch _follow = new() { IsOn = true, OnContent = "Следить", OffContent = "Следить", MinWidth = 0 };
    private readonly ToggleButton _regex = new() { Content = "Regex" };
    private int _source;

    public override bool Cached => false;

    public LogsView(MainWindow shell) : base(shell, "Логи")
    {
        _regex.Click += async (_, _) => await ReloadAsync();
        _level.SelectionChanged += async (_, _) => await ReloadAsync();
        _query.KeyDown += async (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter) await ReloadAsync();
        };
    }

    private Grid? _toolbar;

    /// <summary>Панель фильтров: поиск тянется, остальное по размеру — не обрезается в узком окне.</summary>
    private Grid Toolbar()
    {
        if (_toolbar is not null) return _toolbar;
        var copy = Ui.Button("", () =>
        {
            var package = new DataPackage();
            package.SetText(string.Join(Environment.NewLine, _lines));
            Clipboard.SetContent(package);
            return Task.CompletedTask;
        });
        copy.Content = Art.Icon("\uE8C8");
        ToolTipService.SetToolTip(copy, "Копировать");
        _query.Width = double.NaN;
        _follow.OnContent = _follow.OffContent = "";
        ToolTipService.SetToolTip(_follow, "Следить за новыми строками");
        var bar = new Grid { ColumnSpacing = 8 };
        FrameworkElement[] parts = [_query, _level, _regex, copy, _follow];
        for (var i = 0; i < parts.Length; i++)
        {
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = i == 0 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
            parts[i].VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(parts[i], i);
            bar.Children.Add(parts[i]);
        }
        return _toolbar = bar;
    }

    protected override Task LoadAsync()
    {
        Add(Toolbar());
        _lines.Clear();
        var view = new RichTextBlock
        {
            FontFamily = new FontFamily("Cascadia Mono"),
            FontSize = 12,
            TextWrapping = TextWrapping.Wrap,
            IsTextSelectionEnabled = true,
        };
        var tabs = Segments(_source, i => { _source = i; _ = ReloadAsync(); }, "Все", "Игра", "Ядро", "Лаунчер");
        tabs.HorizontalAlignment = HorizontalAlignment.Left;
        Add(tabs);
        var scroller = new ScrollViewer { Content = view, Height = 500 };
        view.SizeChanged += (_, _) => { if (_follow.IsOn) scroller.ChangeView(null, double.MaxValue, null, true); };
        Add(Ui.Card(scroller));
        _ = Stream(view, Leaving.Token);
        return Task.CompletedTask;
    }

    /// <summary>Строка как на маке: время и DEBUG приглушены, WARN жёлтый,
    /// ERROR красный, найденное поиском выделено.</summary>
    private Microsoft.UI.Xaml.Documents.Paragraph Line(LogEntry e, System.Text.RegularExpressions.Regex? find)
    {
        var level = e.Level.ToString().ToUpperInvariant();
        var color = level switch
        {
            "ERROR" => Ui.Res("SystemFillColorCriticalBrush"),
            "WARN" => Ui.Res("SystemFillColorCautionBrush"),
            "DEBUG" => Ui.Res("TextFillColorSecondaryBrush"),
            "TRACE" => Ui.Res("TextFillColorTertiaryBrush"),
            _ => Ui.Res("TextFillColorPrimaryBrush"),
        };
        var paragraph = new Microsoft.UI.Xaml.Documents.Paragraph();
        void Put(string text, Brush brush, bool found = false)
        {
            if (text.Length == 0) return;
            var run = new Microsoft.UI.Xaml.Documents.Run { Text = text, Foreground = found ? Ui.Res("AccentTextFillColorPrimaryBrush") : brush };
            if (found) run.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
            paragraph.Inlines.Add(run);
        }
        var time = DateTimeOffset.FromUnixTimeMilliseconds(e.TimestampMs).ToLocalTime();
        Put($"{time:HH:mm:ss.fff} ", Ui.Res("TextFillColorSecondaryBrush"));
        var rest = $"[{e.Source}] {level} {e.Target}: {e.Message}";
        var done = 0;
        foreach (System.Text.RegularExpressions.Match match in find?.Matches(rest).Take(20) ?? [])
        {
            if (match.Length == 0) continue;
            Put(rest[done..match.Index], color);
            Put(match.Value, color, found: true);
            done = match.Index + match.Length;
        }
        Put(rest[done..], color);
        return paragraph;
    }

    private System.Text.RegularExpressions.Regex? Finder()
    {
        if (_query.Text.Length == 0) return null;
        var pattern = _regex.IsChecked == true ? _query.Text : System.Text.RegularExpressions.Regex.Escape(_query.Text);
        try { return new(pattern, System.Text.RegularExpressions.RegexOptions.IgnoreCase, TimeSpan.FromMilliseconds(50)); }
        catch (ArgumentException) { return null; }
    }

    private void Placeholder(RichTextBlock view, string text)
    {
        var paragraph = new Microsoft.UI.Xaml.Documents.Paragraph();
        paragraph.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = text });
        view.Blocks.Clear();
        view.Blocks.Add(paragraph);
    }

    private async Task Stream(RichTextBlock view, CancellationToken leaving)
    {
        var filter = new LogFilter();
        if (_level.SelectedIndex > 0) filter.MinLevel = (LogLevel)_level.SelectedIndex;
        if (_query.Text.Length > 0) filter.Query = _query.Text;
        filter.Regex = _regex.IsChecked == true;
        if (_source > 0) filter.Source = _source switch { 1 => LogSource.Game, 2 => LogSource.Core, _ => LogSource.Launcher };
        try
        {
            using var call = Api.Logs.SubscribeLogs(new LogSubscribeRequest { Filter = filter });
            // Рисуем по таймеру и дописываем только новое: окно не тормозит.
            var find = Finder();
            var fresh = true;
            _pending.Clear();
            Placeholder(view, "Строк с такими фильтрами пока нет.");
            var timer = DispatcherQueue.CreateTimer();
            timer.Interval = TimeSpan.FromMilliseconds(250);
            timer.Tick += (_, _) =>
            {
                if (leaving.IsCancellationRequested) { timer.Stop(); return; }
                if (_pending.Count == 0) return;
                if (fresh) view.Blocks.Clear();
                fresh = false;
                while (_pending.TryDequeue(out var next)) view.Blocks.Add(Line(next, find));
                while (view.Blocks.Count > Keep) view.Blocks.RemoveAt(0);
            };
            timer.Start();
            while (await call.ResponseStream.MoveNext(leaving))
            {
                var e = call.ResponseStream.Current;
                var time = DateTimeOffset.FromUnixTimeMilliseconds(e.TimestampMs).ToLocalTime();
                _lines.Enqueue($"{time:HH:mm:ss.fff} [{e.Source}] {e.Level.ToString().ToUpperInvariant()} {e.Target}: {e.Message}");
                if (_lines.Count > Keep) _lines.Dequeue();
                _pending.Enqueue(e);
                if (_pending.Count > Keep) _pending.Dequeue();
            }
        }
        catch (Exception) when (leaving.IsCancellationRequested) { }
        catch (Exception error)
        {
            Placeholder(view, Stardust.Client.ErrorText.Of(error));
        }
    }
}
