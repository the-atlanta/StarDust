using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Core.V1;
using Windows.System;

namespace Stardust.App.Views;

/// <summary>Аккаунт как на маке: модель слева, личность справа, ниже «На сервере».</summary>
internal sealed class AccountView : PageView
{
    private const int Frames = 24;

    public AccountView(MainWindow shell) : base(shell, "Аккаунт") { }

    protected override async Task LoadAsync()
    {
        var profile = await Api.Account.GetProfileAsync(new Empty());
        var right = Ui.Col(8);
        if (profile.HasBanReason) right.Children.Add(Ui.Info(InfoBarSeverity.Error, "Доступ ограничен", profile.BanReason));
        right.Children.Add(NameStyle.Card(Api, profile));
        right.Children.Add(Ui.Text("Безопасность", 14, bold: true));
        var hint = Ui.Text("Коды входа и уведомления", 12, dim: true);
        FrameworkElement link = profile.TelegramLinked
            ? Art.Chip("✓ Привязан")
            : Ui.Button("Привязать", async () =>
            {
                var started = await Api.Auth.StartTelegramLinkAsync(new Empty());
                if (Uri.TryCreate(started.DeepLink, UriKind.Absolute, out var uri)) await Launcher.LaunchUriAsync(uri);
                hint.Text = $"Отправьте боту @{started.BotUsername}: /start {started.Code}. Ждём Telegram…";
                _ = AwaitLink(Leaving.Token);
            });
        right.Children.Add(Ui.Setting("\uE72E", "Telegram", hint, link));
        right.Children.Add(Ui.Text("Профиль", 14, bold: true));
        right.Children.Add(Ui.Setting("\uE77B", "Ник", Ui.Text("Имя на сервере", 12, dim: true), Ui.Text(profile.Username, dim: true)));
        if (profile.HasCoins)
            right.Children.Add(Ui.Setting("\uEA3A", "Монеты", Ui.Text("Баланс на сервере", 12, dim: true), Ui.Text($"{profile.Coins}", bold: true)));
        right.Children.Add(Ui.Button("Выйти", async () =>
        {
            await Api.Auth.LogoutAsync(new Empty());
            Shell.ShowLogin();
        }));

        var model = new Image { Width = 208, Height = 280 };
        var turn = new Slider { Minimum = 0, Maximum = Frames - 1, Width = 200 };
        var name = Ui.Text(profile.Username, 20, bold: true);
        name.HorizontalAlignment = HorizontalAlignment.Center;
        var wardrobe = Ui.Button("Гардероб…", async () =>
        {
            await Wardrobe.ShowAsync(Shell, XamlRoot);
            await ReloadAsync();
        });
        wardrobe.HorizontalAlignment = HorizontalAlignment.Center;
        var card = Ui.Card(Ui.Col(8, model, turn, name, wardrobe));
        card.Width = 240;
        card.VerticalAlignment = VerticalAlignment.Top;
        var columns = new Grid { ColumnSpacing = 20 };
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        columns.ColumnDefinitions.Add(new ColumnDefinition());
        Grid.SetColumn(right, 1);
        columns.Children.Add(card);
        columns.Children.Add(right);
        Add(columns);
        // В узком окне модель и настройки идут друг под другом.
        columns.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        columns.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        columns.RowSpacing = 12;
        columns.SizeChanged += (_, e) =>
        {
            var narrow = e.NewSize.Width < 640;
            Grid.SetColumn(right, narrow ? 0 : 1);
            Grid.SetRow(right, narrow ? 1 : 0);
            Grid.SetColumnSpan(right, narrow ? 2 : 1);
            Grid.SetColumnSpan(card, narrow ? 2 : 1);
            card.HorizontalAlignment = narrow ? HorizontalAlignment.Center : HorizontalAlignment.Left;
        };
        _ = Model(model, turn, Leaving.Token);
        await AddStats(profile);
    }

    /// <summary>Опрашиваем ядро, пока Telegram не подтвердит привязку.</summary>
    private async Task AwaitLink(CancellationToken leaving)
    {
        try
        {
            while (!leaving.IsCancellationRequested)
            {
                await Task.Delay(2000, leaving);
                if (!(await Api.Account.GetProfileAsync(new Empty())).TelegramLinked) continue;
                Notify.Toast("Telegram привязан");
                await ReloadAsync();
                return;
            }
        }
        catch (Exception) { /* Ушли со страницы или ядро не ответило. */ }
    }

    /// <summary>Личные цифры из таблиц рейтинга; без данных раздел не показываем.</summary>
    private async Task AddStats(AccountProfile profile)
    {
        var tiles = Ui.Row(10);
        try
        {
            var boards = await Api.Stats.GetLeaderboardsAsync(new Empty());
            var all = new (IEnumerable<LeaderboardEntry> Rows, string Title, Func<ulong, string> Format)[]
            {
                (boards.Playtime, "наиграно", v => $"{v / 3600} ч"),
                (boards.Deaths, "смертей", v => v.ToString("N0")),
                (boards.BlocksMined, "добыто блоков", v => v.ToString("N0")),
                (boards.Distance, "пройдено", v => $"{v / 100000.0:N0} км"),
            };
            foreach (var (rows, title, format) in all)
                if (rows.FirstOrDefault(e => e.Username == profile.Username) is { } mine)
                    tiles.Children.Add(Tile(format(mine.Value), $"{title} · #{mine.Rank}"));
        }
        catch (Exception)
        {
            // Рейтинг недоступен: остаётся время из профиля.
        }
        if (tiles.Children.Count == 0 && profile.HasPlaytimeSecs)
            tiles.Children.Add(Tile($"{profile.PlaytimeSecs / 3600} ч", "наиграно"));
        if (tiles.Children.Count == 0) return;
        Add(Ui.Text("На сервере", 16, bold: true));
        Add(tiles);
    }

    private static Border Tile(string value, string title)
    {
        var card = Ui.Card(Ui.Col(2, Ui.Text(value, 22, bold: true), Ui.Text(title, 12, dim: true)));
        card.MinWidth = 160;
        return card;
    }

    private async Task Model(Image view, Slider turn, CancellationToken leaving)
    {
        var frames = new byte[Frames][];
        turn.ValueChanged += async (_, e) =>
        {
            if (frames[(int)e.NewValue] is { } png) view.Source = await Ui.Png(png);
        };
        try
        {
            using var call = Api.Account.RenderTurntable(new RenderTurntableRequest
            {
                Frames = Frames,
                Player = new RenderPlayerRequest { Width = 480, Height = 640 },
            });
            while (await call.ResponseStream.MoveNext(leaving))
            {
                var frame = call.ResponseStream.Current;
                if (frame.Index >= Frames) continue;
                frames[frame.Index] = frame.Png.ToByteArray();
                if (frame.Index == (int)turn.Value) view.Source = await Ui.Png(frames[frame.Index]);
            }
        }
        catch (Exception) when (leaving.IsCancellationRequested) { }
        catch (Exception)
        {
            turn.Visibility = view.Visibility = Visibility.Collapsed;
            if (view.Parent is Panel panel) panel.Children.Add(Ui.Text("3D-модель недоступна.", dim: true));
        }
    }
}
