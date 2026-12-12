using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Достижения как на маке: секции по категориям, полоска тира, сортировка, счётчик.</summary>
internal sealed class AchievementsView : PageView
{
    // 1200+ пунктов: строим по категории, а не все сразу.
    private const int PageSize = 100;

    private readonly ComboBox _category = new() { MinWidth = 180 };
    private readonly ComboBox _sort = new()
    {
        ItemsSource = new[] { "Как в игре", "По названию", "Сначала открытые" },
        SelectedIndex = 0,
    };
    private readonly StackPanel _list = new() { Spacing = 4 };
    private List<AchievementItem> _items = [];
    private List<string> _keys = [];

    private static string Title(string key) => key switch
    {
        "adventure" => "Приключения",
        "story" => "Сюжет",
        "nether" => "Незер",
        "end" => "Энд",
        "husbandry" => "Сельское хозяйство",
        "challenges" or "challenge" => "Испытания",
        "goal" => "Цель",
        "task" => "Задача",
        _ => key,
    };

    public AchievementsView(MainWindow shell) : base(shell, "Достижения")
    {
        Action(_category);
        Action(_sort);
        _category.SelectionChanged += (_, _) => Fill();
        _sort.SelectionChanged += (_, _) => Fill();
    }

    protected override async Task LoadAsync()
    {
        var reply = await Api.Achievements.GetAchievementsAsync(new GetAchievementsRequest());
        if (reply.Source == AchievementsSource.Unavailable || reply.Items.Count == 0)
        {
            Add(Empty("", "Достижений пока нет", "Они появятся, когда их отдаст сервер."));
            return;
        }
        // Скрытые показываем только начатые.
        _items = reply.Items.Where(i => !i.Hidden || !i.Locked || i.ProgressCurrent > 0).ToList();
        Add(Ui.Text($"Открыто {_items.Count(i => !i.Locked)} из {_items.Count}", 12, dim: true));
        Add(_list);
        _keys = _items.Select(i => i.Category).Distinct().ToList();
        _category.ItemsSource = _keys.Select(Title).ToList();
        _category.SelectedIndex = 0;
        Fill();
    }

    private void Fill()
    {
        _list.Children.Clear();
        if (_category.SelectedIndex < 0 || _category.SelectedIndex >= _keys.Count) return;
        var category = _keys[_category.SelectedIndex];
        var items = _items.Where(i => i.Category == category);
        items = _sort.SelectedIndex switch
        {
            1 => items.OrderBy(i => i.Title),
            2 => items.OrderBy(i => i.Locked).ThenBy(i => i.Title),
            _ => items,
        };
        var all = items.ToList();
        foreach (var item in all.Take(PageSize))
        {
            var row = Row(item);
            row.Tapped += async (_, _) => await Dialogs.Achievement(XamlRoot, item, Title(item.Category), Title(item.Tier));
            _list.Children.Add(row);
        }
        if (all.Count > PageSize) _list.Children.Add(Ui.Text($"Показаны первые {PageSize} из {all.Count}.", 12, dim: true));
    }

    private static Border Row(AchievementItem item)
    {
        var bar = new Border { Width = 4, CornerRadius = new CornerRadius(2), Background = Art.Hex(item.Color, "AccentFillColorDefaultBrush") };
        var tier = string.Join(" · ", new[] { Title(item.Tier), item.HasPoints ? $"{item.Points} очк." : "" }.Where(p => p.Length > 0));
        var text = Ui.Col(2, Ui.Text(item.Title, bold: true), Ui.Text(item.Description, 12, dim: true), Ui.Text(tier, 11, dim: true));

        var side = Ui.Col(4);
        side.HorizontalAlignment = HorizontalAlignment.Right;
        if (!item.Locked) side.Children.Add(Art.Chip("Открыто"));
        else if (item.HasProgressTotal) side.Children.Add(Ui.Text($"{item.ProgressCurrent} / {item.ProgressTotal}", 12));
        if (item.RewardText.Length > 0) side.Children.Add(Art.Chip(item.RewardText.Replace("minecraft:", "")));

        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(text, 1);
        Grid.SetColumn(side, 2);
        side.VerticalAlignment = VerticalAlignment.Center;
        row.Children.Add(bar);
        row.Children.Add(text);
        row.Children.Add(side);
        return Ui.Card(row);
    }
}

/// <summary>Рейтинг: четыре таблицы, место, голова, значение.</summary>
internal sealed class RatingView : PageView
{
    private readonly StackPanel _list = new() { Spacing = 4 };
    private Leaderboards _boards = new();
    private int _board;

    public RatingView(MainWindow shell) : base(shell, "Рейтинг") { }

    protected override async Task LoadAsync()
    {
        _boards = await Api.Stats.GetLeaderboardsAsync(new Empty());
        var tabs = Segments(_board, i => { _board = i; Fill(); }, "Время в игре", "Смерти", "Добыто блоков", "Дистанция");
        tabs.HorizontalAlignment = HorizontalAlignment.Left;
        Add(tabs);
        if (_boards.Stale) Add(Ui.Text("Сайт не отвечает, показан сохранённый рейтинг.", 12, dim: true));
        Add(_list);
        Fill();
    }

    private void Fill()
    {
        _list.Children.Clear();
        var rows = _board switch { 1 => _boards.Deaths, 2 => _boards.BlocksMined, 3 => _boards.Distance, _ => _boards.Playtime };
        foreach (var entry in rows.Take(50))
        {
            var rank = Ui.Text($"{entry.Rank}", 16, bold: true, dim: entry.Rank > 3);
            if (entry.Rank <= 3) rank.Foreground = Ui.Res("AccentTextFillColorPrimaryBrush");
            rank.Width = 28;
            rank.VerticalAlignment = VerticalAlignment.Center;
            var name = Ui.Text(entry.Username);
            name.VerticalAlignment = VerticalAlignment.Center;
            var card = Ui.Card(Ui.Split(Ui.Row(12, rank, Art.Head(Api, entry.Username, 28), name),
                Ui.Text(Format(entry.Value), dim: true)));
            card.Padding = new Thickness(12, 8, 16, 8);
            _list.Children.Add(card);
        }
        if (_list.Children.Count == 0) _list.Children.Add(Empty("", "Пока мало данных"));
    }

    private string Format(ulong value) => _board switch
    {
        0 => $"{value / 3600} ч",
        3 => $"{value / 100000.0:N1} км",
        _ => value.ToString("N0"),
    };
}
