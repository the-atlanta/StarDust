using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Главная по макету: баннер с «Играть», все игроки, сборка, новость внизу.</summary>
internal sealed class HomeView : PageView
{
    private Action? _refit;
    private Action? _detach;

    public HomeView(MainWindow shell) : base(shell, "")
    {
        SizeChanged += (_, _) => _refit?.Invoke();
        Unloaded += (_, _) => _detach?.Invoke();
        // Баннер у каждой темы свой.
        ActualThemeChanged += async (_, _) => await ReloadAsync();
        // Акцент сменили в настройках Windows — перекрашиваемся на ходу. Событие
        // приходит не из потока окна.
        _system.ColorValuesChanged += (_, _) => DispatcherQueue.TryEnqueue(async () =>
        {
            var accent = Banner.Accent;
            if (accent == _washed) return;
            _washed = accent;
            await ReloadAsync();
        });
    }

    private readonly Windows.UI.ViewManagement.UISettings _system = new();
    private Windows.UI.Color _washed;

    protected override async Task LoadAsync()
    {
        _refit = null;
        _washed = Banner.Accent;
        var manifest = await Api.ManifestAsync();
        await Shell.Launch.RefreshAsync();
        var server = (await Api.Diagnostics.GetDiagnosticsSnapshotAsync(new Empty())).ServerStatus;
        var mods = await Api.OptionalModsAsync();

        if (manifest.Offline) Add(Ui.Info(InfoBarSeverity.Warning, "Офлайн", "Показана сохранённая сборка."));
        AddHero(manifest, server, mods);

        var cards = new Grid { ColumnSpacing = 16, RowSpacing = 16 };
        cards.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1.15, GridUnitType.Star) });
        cards.ColumnDefinitions.Add(new ColumnDefinition());
        cards.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        cards.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var players = PlayersCard(server);
        var build = ModsCard(mods);
        cards.Children.Add(players);
        cards.Children.Add(build);
        // На узком окне карточки встают друг под друга.
        void Arrange()
        {
            var narrow = ActualWidth is > 0 and < 760;
            Grid.SetColumnSpan(players, narrow ? 2 : 1);
            Grid.SetColumnSpan(build, narrow ? 2 : 1);
            Grid.SetColumn(build, narrow ? 0 : 1);
            Grid.SetRow(build, narrow ? 1 : 0);
        }
        _refit = Arrange;
        Arrange();
        Add(cards);
        await AddNews();
    }

    private void AddHero(ManifestState manifest, ServerStatusInfo? server, List<ModChoiceInfo> mods)
    {
        var launch = Shell.Launch;
        var titles = Ui.Col(2, Ui.Text("Stardust", 30, bold: true), Ui.Text($"Minecraft {manifest.McVersion} · {manifest.Loader}", dim: true));
        titles.VerticalAlignment = VerticalAlignment.Center;

        var icon = Art.Icon("\uE768");
        var label = Ui.Text("Играть", 17, bold: true);
        var play = new Button { Content = Ui.Row(10, icon, label), Height = 52, MinWidth = 180, Padding = new Thickness(36, 0, 36, 0) };

        var online = server is not null && server.UnavailableReason.Length == 0;
        var dot = new Microsoft.UI.Xaml.Shapes.Ellipse
        {
            Width = 8, Height = 8, VerticalAlignment = VerticalAlignment.Center,
            Fill = Art.Hex(online ? "#5fd39a" : "#9a97a8", "TextFillColorSecondaryBrush"),
        };
        var parts = new List<string> { online ? "Онлайн" : "Статус сервера недоступен" };
        if (online && server!.HasPlayersOnline) parts.Add($"игроков: {server.PlayersOnline}");
        if (online && server!.HasPingMs) parts.Add($"{server.PingMs} мс");
        var enabled = mods.Where(m => m.Enabled).ToList();
        var size = (ulong)enabled.Where(m => m.HasSizeBytes).Sum(m => (long)m.SizeBytes);
        var summary = $"Модов включено: {enabled.Count} из {mods.Count}" + (size > 0 ? $" · {Ui.Size(size)}" : "");
        var facts = Ui.Col(4, Ui.Row(8, dot, Ui.Text(string.Join(" · ", parts), 13)), Ui.Text(summary, 13, dim: true));
        facts.VerticalAlignment = VerticalAlignment.Center;

        var inside = new Grid { Padding = new Thickness(28, 20, 28, 20), MaxWidth = Column };
        inside.RowDefinitions.Add(new RowDefinition());
        inside.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        inside.Children.Add(Ui.Row(16, Art.Logo(56), titles));
        var bottom = Ui.Row(16, play, facts);
        Grid.SetRow(bottom, 1);
        inside.Children.Add(bottom);

        var progress = new ProgressBar { Maximum = 1 };
        var status = Ui.Text("", 12, dim: true);
        var cancel = new HyperlinkButton { Content = "Отменить" };
        var busy = Ui.Card(Ui.Col(8, Ui.Split(status, cancel), progress));
        var note = Ui.Text("", dim: true);

        void Show()
        {
            icon.Glyph = launch.Running ? "\uE71A" : "\uE768";
            label.Text = launch.Running ? "Остановить" : launch.Busy ? "Запускаем…" : "Играть";
            play.Style = (Style)Application.Current.Resources[launch.Running ? "DefaultButtonStyle" : "AccentButtonStyle"];
            play.IsEnabled = !launch.Busy;
            busy.Visibility = launch.Busy ? Visibility.Visible : Visibility.Collapsed;
            progress.Value = launch.Progress?.Progress ?? 0;
            progress.IsIndeterminate = launch.Busy && progress.Value <= 0;
            status.Text = launch.Progress is { } s ? Describe(s, launch.SecondsLeft) : "Готовимся…";
            note.Text = launch.Note;
            note.Visibility = launch.Note.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        }

        cancel.Click += async (_, _) => await launch.StopAsync();
        play.Click += async (_, _) =>
        {
            if (launch.Running) await launch.StopAsync();
            else await launch.StartAsync();
        };
        launch.Changed += Show;
        _detach?.Invoke();
        _detach = () => launch.Changed -= Show;
        Show();
        inside.HorizontalAlignment = HorizontalAlignment.Stretch;
        Hero(Banner.Make(inside, ActualTheme == ElementTheme.Light));
        Add(Ui.Col(8, busy, note));
        if (Shell.PlayRequested) _ = launch.StartAsync();
        Shell.PlayRequested = false;
    }

    private static string Describe(OperationSnapshot s, long? left)
    {
        var phase = s.Phase switch
        {
            "sync.fetching_manifest" => "Получаем манифест",
            "sync.planning" => "Считаем, что скачать",
            "sync.downloading" => "Скачиваем файлы",
            _ when s.Phase.EndsWith("syncing") => "Скачиваем файлы",
            "launch.checking_env" => "Проверяем окружение",
            _ when s.Phase.EndsWith("preparing_runtime") => "Готовим Java и файлы игры (это долго)",
            "launch.starting_process" => "Запускаем игру",
            _ => s.Phase[(s.Phase.LastIndexOf('.') + 1)..].Replace('_', ' '),
        };
        var text = $"{phase} · {s.Progress:P0}";
        if (s.HasDownloadedBytes && s.HasTotalBytes) text += $" · {Ui.Size(s.DownloadedBytes)} из {Ui.Size(s.TotalBytes)}";
        if (left is { } secs) text += secs < 60 ? $" · осталось ~{secs} с" : $" · осталось ~{secs / 60} мин";
        return text;
    }

    private Border Card(string title, string detail, string link, string target, UIElement body)
    {
        var all = new HyperlinkButton { Content = link, Padding = new Thickness(4, 0, 4, 0) };
        all.Click += (_, _) => Shell.Navigate(target);
        var name = Ui.Text(title, 15, bold: true);
        var count = Ui.Text(detail, 12, dim: true);
        name.VerticalAlignment = count.VerticalAlignment = VerticalAlignment.Center;
        var card = Ui.Card(Ui.Col(8, Ui.Split(Ui.Row(8, name, count), all), body));
        card.Padding = new Thickness(16, 14, 16, 14);
        card.VerticalAlignment = VerticalAlignment.Stretch;
        return card;
    }

    /// <summary>Строка списка: вся кликабельна, с подсветкой при наведении.</summary>
    private static Button Line(FrameworkElement content, double height)
    {
        var button = new Button
        {
            Content = content,
            Height = height,
            Padding = new Thickness(4, 0, 4, 0),
            BorderThickness = new Thickness(0),
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        return button;
    }

    /// <summary>Все игроки сразу, в две колонки.</summary>
    private Border PlayersCard(ServerStatusInfo? server)
    {
        if (server is null || server.UnavailableReason.Length > 0)
            return Card("Игроки онлайн", "", "Все игроки", "server", Ui.Text("Статус сервера недоступен.", 12, dim: true));
        var grid = new Grid { ColumnSpacing = 8, RowSpacing = 4 };
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        for (var i = 0; i < server.PlayerNames.Count; i++)
        {
            var name = server.PlayerNames[i];
            var text = Ui.Text(name);
            text.VerticalAlignment = VerticalAlignment.Center;
            text.TextWrapping = TextWrapping.NoWrap;
            text.TextTrimming = TextTrimming.CharacterEllipsis;
            var line = Line(Ui.Row(10, Art.Head(Api, name, 26), text), 36);
            line.Click += (_, _) => Shell.Navigate("server");
            if (i % 2 == 0) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(line, i / 2);
            Grid.SetColumn(line, i % 2);
            grid.Children.Add(line);
        }
        var count = !server.HasPlayersOnline ? "" : server.HasPlayersMax ? $"{server.PlayersOnline} из {server.PlayersMax}" : $"{server.PlayersOnline}";
        UIElement body = server.PlayerNames.Count > 0 ? grid : Ui.Text("Сейчас никого нет.", 12, dim: true);
        return Card("Игроки онлайн", count, "Все игроки", "server", body);
    }

    private Border ModsCard(List<ModChoiceInfo> mods)
    {
        var rows = new StackPanel { Spacing = 4 };
        foreach (var mod in mods) rows.Children.Add(ModLine(mod));
        if (mods.Count == 0) rows.Children.Add(Ui.Text("Необязательных модов в сборке нет.", 12, dim: true));
        return Card("Сборка", "", "Настроить", "build", rows);
    }

    private static readonly string[] Tints = ["#9fd8f5", "#a99cf5", "#8fd9b3", "#f6d58a", "#f5a9c4"];

    /// <summary>Значок из jar мода, а без него — цветная плитка с буквой.</summary>
    internal static Border ModIcon(ModChoiceInfo mod, string title)
    {
        var letter = Ui.Text(title.Length > 0 ? title[..1].ToUpperInvariant() : "?", 15, bold: true);
        letter.Foreground = Art.Hex("#1a1530", "TextFillColorPrimaryBrush");
        letter.HorizontalAlignment = HorizontalAlignment.Center;
        letter.VerticalAlignment = VerticalAlignment.Center;
        var tile = new Border
        {
            Width = 40, Height = 40, CornerRadius = WinStyle.Radius(8), Child = letter,
            Background = Art.Hex(Tints[title.Sum(c => c) % Tints.Length], "SubtleFillColorSecondaryBrush"),
        };
        if (!mod.IconPng.IsEmpty) _ = Picture(tile, mod.IconPng.ToByteArray());
        return tile;
    }

    private static async Task Picture(Border tile, byte[] png)
    {
        try
        {
            var source = await Ui.Png(png);
            tile.Background = null;
            tile.Child = new Image { Source = source };
        }
        catch (Exception)
        {
            // Значок не разобрался — остаётся буква.
        }
    }

    /// <summary>Значок, название с версией, описание и переключатель.</summary>
    private Grid ModLine(ModChoiceInfo mod)
    {
        var title = CoreClient.ModName(mod);
        var name = Ui.Text(title, 14, bold: true);
        var version = Ui.Text(mod.Version, 12, dim: true);
        version.VerticalAlignment = VerticalAlignment.Bottom;
        var about = mod.Description.Length > 0 ? mod.Description.ReplaceLineEndings(" ")
            : mod.HasSizeBytes ? Ui.Size(mod.SizeBytes) : "";
        var detail = Ui.Text(about, 12, dim: true);
        detail.TextWrapping = TextWrapping.NoWrap;
        detail.TextTrimming = TextTrimming.CharacterEllipsis;
        var toggle = new ToggleSwitch { IsOn = mod.Enabled, MinWidth = 0, OnContent = "", OffContent = "" };

        var row = new Grid { ColumnSpacing = 12, Padding = new Thickness(0, 6, 0, 6) };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var tile = ModIcon(mod, title);
        var texts = Ui.Col(2, Ui.Row(8, name, version), detail);
        tile.VerticalAlignment = texts.VerticalAlignment = toggle.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(texts, 1);
        Grid.SetColumn(toggle, 2);
        row.Children.Add(tile);
        row.Children.Add(texts);
        row.Children.Add(toggle);
        ToolTipService.SetToolTip(texts, mod.HasSizeBytes ? $"{about}\n{Ui.Size(mod.SizeBytes)}" : about);

        var reverting = false;
        toggle.Toggled += async (_, _) =>
        {
            if (reverting) return;
            var key = Api.Instance;
            try
            {
                await Api.Modpack.SetModEnabledAsync(new SetModEnabledRequest
                {
                    ServerId = key.ServerId, BuildKey = key.BuildKey, Loader = key.Loader,
                    ModId = mod.ModId, Enabled = toggle.IsOn,
                });
                mod.Enabled = toggle.IsOn;
            }
            catch (Exception error)
            {
                reverting = true;
                toggle.IsOn = mod.Enabled;
                reverting = false;
                await Ui.Alert(row, ErrorText.Of(error));
            }
        };
        return row;
    }

    /// <summary>Значок, текст на всю свободную ширину (с многоточием) и дата.</summary>
    private static Grid NewsLine(FrameworkElement text, FrameworkElement date)
    {
        var line = new Grid { ColumnSpacing = 12 };
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.ColumnDefinitions.Add(new ColumnDefinition());
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var icon = Art.Icon("\uE789");
        icon.VerticalAlignment = date.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(text, 1);
        Grid.SetColumn(date, 2);
        line.Children.Add(icon);
        line.Children.Add(text);
        line.Children.Add(date);
        return line;
    }

    private async Task AddNews()
    {
        var post = (await Api.News.ListNewsAsync(new Empty())).Posts.FirstOrDefault();
        if (post is null) return;
        var excerpt = Ui.Text(post.Markdown.ReplaceLineEndings(" "), 12, dim: true);
        excerpt.TextWrapping = TextWrapping.NoWrap;
        excerpt.TextTrimming = TextTrimming.CharacterEllipsis;
        var date = DateTimeOffset.TryParse(post.CreatedAt, out var parsed) ? parsed.ToString("d MMM") : "";
        var button = new Button
        {
            Content = NewsLine(Ui.Col(2, Ui.Text(post.Title, 14, bold: true), excerpt), Ui.Text(date, 12, dim: true)),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(14, 10, 14, 10),
        };
        button.Click += (_, _) => Shell.Navigate("news");
        Pin(button);
    }
}

/// <summary>Сглаженный остаток времени, как на маке: показываем через 5 с и округляем.</summary>
internal sealed class Estimate
{
    private DateTime? _first;
    private DateTime _last;
    private double _smoothed;

    public void Add(long? eta)
    {
        if (eta is not > 0)
        {
            _first = null;
            return;
        }
        var now = DateTime.UtcNow;
        _smoothed = _first is null
            ? eta.Value
            : Math.Max(_smoothed - (now - _last).TotalSeconds, 0) * 0.85 + eta.Value * 0.15;
        _first ??= now;
        _last = now;
    }

    public long? Seconds()
    {
        if (_first is null || DateTime.UtcNow - _first < TimeSpan.FromSeconds(5)) return null;
        var value = (long)Math.Round(_smoothed);
        return value < 60 ? Math.Max((value + 4) / 5 * 5, 5) : (value + 30) / 60 * 60;
    }
}
