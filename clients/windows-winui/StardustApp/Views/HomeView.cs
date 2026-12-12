using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Главная как на маке: шапка, большая кнопка, игроки и моды, свежая новость.</summary>
internal sealed class HomeView : PageView
{
    private const double RowPitch = 32;
    /// <summary>Высота всего, что выше строк карточки, плюс нижние поля окна.</summary>
    private const double Above = 340;

    private Action? _refit;

    public HomeView(MainWindow shell) : base(shell, "") => SizeChanged += (_, _) => _refit?.Invoke();

    protected override async Task LoadAsync()
    {
        _refit = null;
        var manifest = await Api.ManifestAsync();
        var game = await Api.Minecraft.GetGameStateAsync(new Empty());

        var titles = Ui.Col(2, Ui.Text("Stardust", 28, bold: true),
            Ui.Text($"Minecraft {manifest.McVersion} · {manifest.Loader}", dim: true));
        titles.VerticalAlignment = VerticalAlignment.Center;
        Add(Ui.Row(14, Art.Logo(56), titles));
        if (manifest.Offline) Add(Ui.Info(InfoBarSeverity.Warning, "Офлайн", "Показана сохранённая сборка."));
        AddLaunch(game.State == "running");

        var cards = new Grid { ColumnSpacing = 12 };
        cards.ColumnDefinitions.Add(new ColumnDefinition());
        cards.ColumnDefinitions.Add(new ColumnDefinition());
        var players = await PlayersCard();
        var mods = await ModsCard();
        Grid.SetColumn(mods, 1);
        cards.Children.Add(players);
        cards.Children.Add(mods);
        Add(cards);
        await AddNews();
    }

    private void AddLaunch(bool running)
    {
        var icon = Art.Icon(running ? "" : "");
        var label = Ui.Text(running ? "Остановить" : "Играть", 16, bold: true);
        var play = new Button
        {
            Content = Ui.Row(10, icon, label),
            Style = (Style)Application.Current.Resources["AccentButtonStyle"],
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Height = 44,
        };
        void Show(bool isRunning)
        {
            icon.Glyph = isRunning ? "" : "";
            label.Text = isRunning ? "Остановить" : "Играть";
            play.Style = (Style)Application.Current.Resources[isRunning ? "DefaultButtonStyle" : "AccentButtonStyle"];
        }
        var progress = new ProgressBar { Maximum = 1 };
        var status = Ui.Text("", 12, dim: true);
        var cancel = new HyperlinkButton { Content = "Отменить" };
        var busy = Ui.Card(Ui.Col(8, Ui.Split(status, cancel), progress));
        busy.Visibility = Visibility.Collapsed;
        var stage = Ui.Text("Готовимся…");
        var bar = new ProgressBar { Maximum = 1, IsIndeterminate = true, MinHeight = 14, CornerRadius = new CornerRadius(7) };
        var estimate = new Estimate();
        var dialog = new ContentDialog
        {
            Title = "Запуск Stardust",
            Content = Ui.Col(12, stage, bar),
            PrimaryButtonText = "Скрыть",
            SecondaryButtonText = "Отменить",
            DefaultButton = ContentDialogButton.Primary,
        };
        var note = Ui.Text("", dim: true);
        note.Visibility = Visibility.Collapsed;
        note.RegisterPropertyChangedCallback(TextBlock.TextProperty, (_, _) =>
            note.Visibility = note.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed);
        var operation = "";

        cancel.Click += async (_, _) => await Guard(note,
            async () => await Api.Minecraft.CancelLaunchAsync(new CancelLaunchRequest { OperationId = operation }));
        dialog.SecondaryButtonClick += async (_, _) => await Guard(note,
            async () => await Api.Minecraft.CancelLaunchAsync(new CancelLaunchRequest { OperationId = operation }));
        play.Click += async (_, _) => await Guard(note, async () =>
        {
            var current = await Api.Minecraft.GetGameStateAsync(new Empty());
            if (current.State == "running")
            {
                await Api.Minecraft.CancelLaunchAsync(new CancelLaunchRequest { OperationId = current.OperationId });
                Show(false);
                return;
            }
            play.IsEnabled = false;
            busy.Visibility = Visibility.Visible;
            note.Text = "";
            var open = false;
            try
            {
                operation = (await Api.Minecraft.LaunchAsync(Api.Instance.ToLaunchRequest())).OperationId;
                dialog.XamlRoot = XamlRoot;
                _ = dialog.ShowAsync();
                open = true;
                var last = await CoreClient.WatchAsync(
                    Api.Minecraft.SubscribeOperation(new SubscribeOperationRequest { OperationId = operation }),
                    s =>
                    {
                        progress.Value = bar.Value = s.Progress;
                        bar.IsIndeterminate = s.Progress <= 0;
                        estimate.Add(s.HasEtaSecs ? s.EtaSecs : null);
                        status.Text = stage.Text = Describe(s, estimate.Seconds());
                    });
                if (last?.State == "failed") note.Text = ErrorText.Of(last.Error);
                else if (last?.State == "cancelled") note.Text = "Запуск отменён.";
                else
                {
                    Show(true);
                    Notify.Toast("Игра запущена");
                }
            }
            finally
            {
                if (open) dialog.Hide();
                play.IsEnabled = true;
                busy.Visibility = Visibility.Collapsed;
            }
        });

        Add(Ui.Col(8, play, busy, note));
        if (Shell.PlayRequested && !running)
        {
            Shell.PlayRequested = false;
            // Автоматизация нажатия: тот же путь, что и мышью.
            play.Loaded += (_, _) => new Microsoft.UI.Xaml.Automation.Peers.ButtonAutomationPeer(play).Invoke();
        }
        Shell.PlayRequested = false;
    }

    private static async Task Guard(TextBlock note, Func<Task> action)
    {
        try { await action(); }
        catch (Exception error) { note.Text = ErrorText.Of(error); }
    }

    private static string Describe(OperationSnapshot s, long? left)
    {
        var phase = s.Phase switch
        {
            "sync.fetching_manifest" => "Получаем манифест",
            "sync.planning" => "Считаем, что скачать",
            "sync.downloading" => "Скачиваем файлы",
            "launch.checking_env" => "Проверяем окружение",
            "launch.starting_process" => "Запускаем игру",
            _ => s.Phase[(s.Phase.LastIndexOf('.') + 1)..].Replace('_', ' '),
        };
        var text = $"{phase} · {s.Progress:P0}";
        if (s.HasDownloadedBytes && s.HasTotalBytes) text += $" · {Ui.Size(s.DownloadedBytes)} из {Ui.Size(s.TotalBytes)}";
        if (left is { } secs) text += secs < 60 ? $" · осталось ~{secs} с" : $" · осталось ~{secs / 60} мин";
        return text;
    }

    private Border Card(string title, UIElement? chip, string target, StackPanel rows)
    {
        var all = new HyperlinkButton { Content = "Все", Padding = new Thickness(4, 0, 4, 0) };
        all.Click += (_, _) => Shell.Navigate(target);
        var name = Ui.Text(title, 14, bold: true);
        name.VerticalAlignment = VerticalAlignment.Center;
        var header = Ui.Row(8, name);
        if (chip is FrameworkElement chips)
        {
            header.Children.Add(chips);
            SizeChanged += (_, e) => chips.Visibility = e.NewSize.Width < 620 ? Visibility.Collapsed : Visibility.Visible;
        }
        var card = Ui.Card(Ui.Col(10, Ui.Split(header, all), rows));
        card.Padding = new Thickness(8, 14, 8, 8);
        ((StackPanel)card.Child).Children.OfType<Grid>().First().Margin = new Thickness(8, 0, 8, 0);
        // Клик по свободному месту карточки открывает раздел, как на маке.
        card.Tapped += (_, _) => Shell.Navigate(target);
        return card;
    }

    /// <summary>Строка списка: вся кликабельна, с подсветкой при наведении.</summary>
    private static Button Line(FrameworkElement content, Action click)
    {
        var button = new Button
        {
            Content = content,
            Height = RowPitch - 2,
            Padding = new Thickness(8, 0, 8, 0),
            BorderThickness = new Thickness(0),
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        button.Click += (_, _) => click();
        button.Tapped += (_, e) => e.Handled = true;
        return button;
    }

    /// <summary>Показывает все строки, что помещаются по высоте; «ещё N» только при переполнении.</summary>
    private void Fit(StackPanel rows, IReadOnlyList<Func<UIElement>> lines, string target)
    {
        var shown = -1;
        void Draw()
        {
            var room = (int)Math.Max(1, (ActualHeight - Above) / RowPitch);
            var fit = lines.Count <= room ? lines.Count : Math.Max(1, room - 1);
            if (fit == shown) return;
            shown = fit;
            rows.Children.Clear();
            foreach (var line in lines.Take(fit)) rows.Children.Add(line());
            if (lines.Count > fit)
                rows.Children.Add(Line(Ui.Text($"ещё {lines.Count - fit}", 12, dim: true), () => Shell.Navigate(target)));
        }
        _refit += Draw;
        Draw();
    }

    private async Task<Border> PlayersCard()
    {
        var server = (await Api.Diagnostics.GetDiagnosticsSnapshotAsync(new Empty())).ServerStatus;
        var rows = new StackPanel { Spacing = 2 };
        if (server is null || server.UnavailableReason.Length > 0)
        {
            rows.Children.Add(Ui.Text("Статус сервера недоступен.", 12, dim: true));
            return Card("Игроки онлайн", null, "server", rows);
        }
        Fit(rows, server.PlayerNames.Select(name => (Func<UIElement>)(() =>
        {
            var text = Ui.Text(name);
            text.VerticalAlignment = VerticalAlignment.Center;
            return Line(Ui.Row(8, Art.Head(Api, name, 22), text), () => Shell.Navigate("server"));
        })).ToList(), "server");
        var chips = Ui.Row(6);
        if (server.HasPlayersOnline) chips.Children.Add(Art.Chip($"{server.PlayersOnline}"));
        if (server.HasPingMs) chips.Children.Add(Art.Chip($"{server.PingMs} мс"));
        return Card("Игроки онлайн", chips, "server", rows);
    }

    private async Task<Border> ModsCard()
    {
        var mods = (await Api.Modpack.GetModChoicesAsync(Api.Instance.ToInstanceRequest())).Choices;
        var rows = new StackPanel { Spacing = 2 };
        Fit(rows, mods.Select(mod => (Func<UIElement>)(() => ModLine(mod))).ToList(), "build");
        return Card("Моды", null, "build", rows);
    }

    /// <summary>Как на маке: клик по необязательному моду включает и выключает его.</summary>
    private Button ModLine(ModChoiceInfo mod)
    {
        var mark = Art.Icon(mod.Enabled ? "\uE73E" : "\uEA3A", 12);
        var name = Ui.Text(mod.DisplayName.Length > 0 ? mod.DisplayName : mod.ModId);
        var line = Line(Ui.Split(Ui.Row(8, mark, name), Ui.Text(mod.Version, 12, dim: true)), () => { });
        line.Click += async (_, _) =>
        {
            if (!mod.Optional)
            {
                Shell.Navigate("build");
                return;
            }
            var key = Api.Instance;
            try
            {
                await Api.Modpack.SetModEnabledAsync(new SetModEnabledRequest
                {
                    ServerId = key.ServerId, BuildKey = key.BuildKey, Loader = key.Loader,
                    ModId = mod.ModId, Enabled = !mod.Enabled,
                });
                mod.Enabled = !mod.Enabled;
                mark.Glyph = mod.Enabled ? "\uE73E" : "\uEA3A";
            }
            catch (Exception error)
            {
                await Ui.Alert(line, ErrorText.Of(error));
            }
        };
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
            Content = Ui.Split(Ui.Row(12, Art.Icon("\uE789"), Ui.Col(2, Ui.Text(post.Title, 14, bold: true), excerpt)), Ui.Text(date, 12, dim: true)),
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
