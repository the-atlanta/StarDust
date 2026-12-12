using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Достижения по макету: общий прогресс, фильтры, карточки в две колонки.</summary>
internal sealed class AchievementsView : PageView
{
    // 1200+ пунктов: показываем порциями.
    private const int PageSize = 60;
    // Цвета типов — не из акцента: по ним тип узнаётся при любой теме.
    private const string Task_ = "#7f9cc9", Goal = "#a99cf5", Challenge = "#f6d58a";

    private readonly Grid _cards = new() { ColumnSpacing = 12, RowSpacing = 12 };
    private readonly Button _more = new() { Content = "Показать ещё", HorizontalAlignment = HorizontalAlignment.Center };
    private readonly List<ToggleButton> _chips = [];
    private List<AchievementItem> _items = [];
    private string _version = "";
    private string? _category;
    private int _filter;
    private int _shown;

    private static string Title(string key) => key switch
    {
        "adventure" => "Приключения",
        "story" => "Сюжет",
        "nether" => "Незер",
        "end" => "Энд",
        "husbandry" => "Сельское хозяйство",
        "challenges" or "challenge" => "Испытание",
        "goal" => "Цель",
        "task" => "Задача",
        _ => key,
    };

    public AchievementsView(MainWindow shell) : base(shell, "Достижения")
    {
        _more.Click += (_, _) => Append();
        SizeChanged += (_, _) => Arrange();
    }

    protected override async Task LoadAsync()
    {
        var reply = await Api.Achievements.GetAchievementsAsync(new GetAchievementsRequest());
        if (reply.Source == AchievementsSource.Unavailable || reply.Items.Count == 0)
        {
            Add(Empty("", "Достижений пока нет", "Они появятся, когда их отдаст сервер."));
            return;
        }
        _version = (await Api.ManifestAsync()).McVersion;
        // Скрытые показываем только начатые.
        _items = reply.Items.Where(i => !i.Hidden || !i.Locked || i.ProgressCurrent > 0).ToList();

        var open = _items.Count(i => !i.Locked);
        var total = new ProgressBar { Width = 280, Maximum = _items.Count, Value = open, VerticalAlignment = VerticalAlignment.Center };
        Add(Ui.Row(12, total, Ui.Text($"{open} из {_items.Count} · {100 * open / Math.Max(1, _items.Count)}%", 13, dim: true)));
        Add(Filters());
        Add(Ui.Row(20, Legend(Task_, "Задача"), Legend(Goal, "Цель"), Legend(Challenge, "Испытание")));
        _cards.ColumnDefinitions.Clear();
        _cards.ColumnDefinitions.Add(new ColumnDefinition());
        _cards.ColumnDefinitions.Add(new ColumnDefinition());
        Add(_cards);
        Add(_more);
        Fill();
    }

    private StackPanel Filters()
    {
        _chips.Clear();
        var row = Ui.Row(8);
        foreach (var (name, index) in new[] { "Все", "Открытые", "Близко к открытию" }.Select((n, i) => (n, i)))
        {
            var chip = new ToggleButton { Content = name, CornerRadius = WinStyle.Radius(16), IsChecked = index == _filter };
            chip.Click += (_, _) =>
            {
                _filter = index;
                for (var i = 0; i < _chips.Count; i++) _chips[i].IsChecked = i == index;
                Fill();
            };
            _chips.Add(chip);
            row.Children.Add(chip);
        }
        var category = new DropDownButton { Content = _category is null ? "Все категории" : Title(_category), CornerRadius = WinStyle.Radius(16) };
        var menu = new MenuFlyout();
        foreach (var key in new string?[] { null }.Concat(_items.Select(i => i.Category).Distinct()))
        {
            var item = new MenuFlyoutItem { Text = key is null ? "Все категории" : Title(key) };
            item.Click += (_, _) => { _category = key; category.Content = item.Text; Fill(); };
            menu.Items.Add(item);
        }
        category.Flyout = menu;
        row.Children.Add(category);
        return row;
    }

    private static StackPanel Legend(string color, string name)
    {
        var square = new Border { Width = 10, Height = 10, CornerRadius = WinStyle.Radius(3), Background = Art.Hex(color, "TextFillColorSecondaryBrush") };
        square.VerticalAlignment = VerticalAlignment.Center;
        return Ui.Row(6, square, Ui.Text(name, 12, dim: true));
    }

    private static double Ratio(AchievementItem i) =>
        !i.Locked ? 1 : i.HasProgressTotal && i.ProgressTotal > 0 ? (double)i.ProgressCurrent / i.ProgressTotal : 0;

    private List<AchievementItem> Matching()
    {
        var items = _items.Where(i => _category is null || i.Category == _category);
        items = _filter switch
        {
            1 => items.Where(i => !i.Locked),
            2 => items.Where(i => i.Locked && Ratio(i) >= 0.5).OrderByDescending(Ratio),
            _ => items,
        };
        return items.ToList();
    }

    private void Fill()
    {
        _cards.Children.Clear();
        _cards.RowDefinitions.Clear();
        _shown = 0;
        Append();
    }

    private void Append()
    {
        var all = Matching();
        foreach (var item in all.Skip(_shown).Take(PageSize)) _cards.Children.Add(Card(item));
        _shown = Math.Min(all.Count, _shown + PageSize);
        _more.Visibility = _shown < all.Count ? Visibility.Visible : Visibility.Collapsed;
        Arrange();
        if (all.Count == 0)
        {
            var none = Ui.Text("Здесь пока ничего.", dim: true);
            _cards.Children.Add(none);
            Grid.SetColumnSpan(none, 2);
        }
    }

    private void Arrange()
    {
        var columns = ActualWidth is > 0 and < 760 ? 1 : 2;
        var index = 0;
        foreach (var card in _cards.Children.OfType<Border>())
        {
            if (index % columns == 0 && _cards.RowDefinitions.Count <= index / columns)
                _cards.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(card, index / columns);
            Grid.SetColumn(card, index % columns);
            Grid.SetColumnSpan(card, columns == 1 ? 2 : 1);
            index++;
        }
    }

    private static string Reward(AchievementItem item)
    {
        if (item.RewardXp > 0) return $"+{item.RewardXp} XP";
        if (item.RewardItems.FirstOrDefault() is { } first)
        {
            var name = first.Name.Length > 0 ? first.Name : "Предмет";
            return first.Count > 1 ? $"{name} ×{first.Count}" : name;
        }
        return item.HasPoints && item.Points > 0 ? $"+{item.Points} очк." : "";
    }

    private Border Card(AchievementItem item)
    {
        var tier = item.Tier is "goal" ? Goal : item.Tier is "challenge" or "challenges" ? Challenge : Task_;
        var color = Art.Hex(tier, "TextFillColorSecondaryBrush");

        var picture = new Image { Width = 30, Height = 30 };
        var frame = new Border
        {
            Width = 48, Height = 48, CornerRadius = WinStyle.Radius(10),
            BorderThickness = new Thickness(2), BorderBrush = color, Child = picture,
            VerticalAlignment = VerticalAlignment.Top,
        };
        _ = Icon(picture, item);

        var title = Ui.Text(item.Title, 14, bold: true);
        var reward = Ui.Text(Reward(item), 12, dim: item.Locked);
        reward.HorizontalAlignment = HorizontalAlignment.Right;
        var head = new Grid { ColumnSpacing = 8 };
        head.ColumnDefinitions.Add(new ColumnDefinition());
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(reward, 1);
        head.Children.Add(title);
        head.Children.Add(reward);

        var total = item.HasProgressTotal && item.ProgressTotal > 0 ? item.ProgressTotal : 1;
        var current = !item.Locked ? total : item.HasProgressCurrent ? item.ProgressCurrent : 0;
        var bar = new ProgressBar { Maximum = total, Value = current, Foreground = color, VerticalAlignment = VerticalAlignment.Center };
        var count = Ui.Text($"{current} / {total}", 12, dim: true);
        var progress = new Grid { ColumnSpacing = 10 };
        progress.ColumnDefinitions.Add(new ColumnDefinition());
        progress.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(count, 1);
        progress.Children.Add(bar);
        progress.Children.Add(count);

        var text = Ui.Col(4, head, Ui.Text(item.Description, 12, dim: true), progress);
        var row = new Grid { ColumnSpacing = 14 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        Grid.SetColumn(text, 1);
        row.Children.Add(frame);
        row.Children.Add(text);

        var card = Ui.Card(row);
        card.Padding = new Thickness(16, 14, 16, 14);
        // Открытые подсвечены рамкой цвета типа.
        if (!item.Locked) card.BorderBrush = color;
        card.Tapped += async (_, _) => await Dialogs.Achievement(XamlRoot, item, Title(item.Category), Title(item.Tier));
        return card;
    }

    private async Task Icon(Image target, AchievementItem item)
    {
        if (item.IconItem.Length == 0 || _version.Length == 0) return;
        try
        {
            var reply = await Api.Assets.GetItemIconAsync(new GetItemIconRequest { Version = _version, ItemId = item.IconItem });
            if (reply.Png.Length > 0) target.Source = await Art.Pixelated(reply.Png.ToByteArray(), 64);
        }
        catch (Exception)
        {
            // Без значка остаётся пустая рамка цвета типа.
        }
    }
}
